package io.github.l41n_pr0t0.klink

import android.content.Context
import java.net.HttpURLConnection
import java.net.URL
import org.json.JSONObject

/** A newer Knit on GitHub: its version and the page to get it from. */
data class Update(val version: String, val page: String)

/** Looks on GitHub for a newer release. Only the button in Settings starts it; Knit never looks by itself. */
object Updates {
    fun installed(context: Context): String = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty()

    /** The latest release if it is newer than [installed], else null. Throws when GitHub can't be asked. Blocks. */
    fun check(installed: String): Update? {
        val c = URL("https://api.github.com/repos/l41n-pr0t0/Knit/releases/latest").openConnection() as HttpURLConnection
        c.connectTimeout = 8000
        c.readTimeout = 8000
        c.setRequestProperty("User-Agent", "Knit") // GitHub refuses requests without one
        try {
            return newer(c.inputStream.bufferedReader().readText(), installed)
        } finally {
            c.disconnect()
        }
    }

    internal fun newer(release: String, installed: String): Update? {
        val r = JSONObject(release)
        val version = r.getString("tag_name").removePrefix("v")
        return Update(version, r.getString("html_url")).takeIf { compare(version, installed) > 0 }
    }

    /** By number, so 0.10.0 is after 0.9.0. */
    private fun compare(a: String, b: String): Int {
        fun parts(v: String) = v.split('.').map { p -> p.takeWhile(Char::isDigit).toIntOrNull() ?: 0 }
        val (x, y) = parts(a) to parts(b)
        return (0 until maxOf(x.size, y.size)).map { (x.getOrNull(it) ?: 0).compareTo(y.getOrNull(it) ?: 0) }.firstOrNull { it != 0 } ?: 0
    }
}
