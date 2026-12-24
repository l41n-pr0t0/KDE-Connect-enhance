package io.github.l41n_pr0t0.klink

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.widget.Toast
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** [apk]: the app of that release, with its [sha256]; null when the release has none. */
data class Update(val version: String, val page: String, val apk: String? = null, val sha256: String? = null)

/** Looks on GitHub for a newer release and installs it. Only the button in Settings starts either; Knit never looks by itself. */
object Updates {
    private const val DOWNLOADS = "https://github.com/l41n-pr0t0/Knit/releases/download/"

    fun installed(context: Context): String = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty()

    /** The latest release if it is newer than [installed], else null. Throws when GitHub can't be asked. Blocks. */
    fun check(installed: String): Update? =
        open("https://api.github.com/repos/l41n-pr0t0/Knit/releases/latest") { newer(it.inputStream.bufferedReader().readText(), installed) }

    private fun <T> open(url: String, use: (HttpURLConnection) -> T): T {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 8000
        c.readTimeout = 15000
        c.setRequestProperty("User-Agent", "Knit") // GitHub refuses requests without one
        try {
            return use(c)
        } finally {
            c.disconnect()
        }
    }

    internal fun newer(release: String, installed: String): Update? {
        val r = JSONObject(release)
        val version = r.getString("tag_name").removePrefix("v")
        val assets = r.optJSONArray("assets")
        val app = (0 until (assets?.length() ?: 0)).map { assets!!.getJSONObject(it) }
            .find { it.getString("name").endsWith(".apk") && it.getString("browser_download_url").startsWith(DOWNLOADS) }
        val sum = app?.optString("digest")?.takeIf { it.startsWith("sha256:") }?.removePrefix("sha256:")
        return Update(version, r.getString("html_url"), app?.getString("browser_download_url").takeIf { sum != null }, sum)
            .takeIf { compare(version, installed) > 0 }
    }

    /**
     * Downloads the app straight into Android's installer, which asks the user and takes it only when it
     * is signed like this one. Throws when it can't be downloaded or is not the file GitHub lists. Blocks.
     */
    fun install(context: Context, update: Update, progress: (Int) -> Unit) {
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(context.packageName) }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                val sum = MessageDigest.getInstance("SHA-256")
                open(update.apk!!) { c ->
                    val all = c.contentLengthLong
                    session.openWrite("knit.apk", 0, all).use { out ->
                        val buffer = ByteArray(1 shl 16)
                        var done = 0L
                        c.inputStream.use { input ->
                            while (true) {
                                val n = input.read(buffer)
                                if (n < 0) break
                                out.write(buffer, 0, n)
                                sum.update(buffer, 0, n)
                                done += n
                                if (all > 0) progress((done * 100 / all).toInt())
                            }
                        }
                        session.fsync(out)
                    }
                }
                if (sum.digest().joinToString("") { "%02x".format(it) } != update.sha256) throw IOException("not the file GitHub lists")
                // Mutable: Android puts its answer in.
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                session.commit(PendingIntent.getBroadcast(context, id, Intent(context, UpdateReceiver::class.java), flags).intentSender)
            }
        } catch (e: Exception) {
            runCatching { installer.abandonSession(id) }
            throw e
        }
    }

    /** By number, so 0.10.0 is after 0.9.0. */
    private fun compare(a: String, b: String): Int {
        fun parts(v: String) = v.split('.').map { p -> p.takeWhile(Char::isDigit).toIntOrNull() ?: 0 }
        val (x, y) = parts(a) to parts(b)
        return (0 until maxOf(x.size, y.size)).map { (x.getOrNull(it) ?: 0).compareTo(y.getOrNull(it) ?: 0) }.firstOrNull { it != 0 } ?: 0
    }
}

/** Shows Android's question about an update, and starts Knit again after one: installing it closed the service. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            // Refused in the background on some phones; the next start of the app does it then.
            runCatching { context.startForegroundService(Intent(context, KlinkService::class.java)) }
            return
        }
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> {}
            else -> Toast.makeText(context, context.getString(R.string.update_not_installed), Toast.LENGTH_LONG).show()
        }
    }
}
