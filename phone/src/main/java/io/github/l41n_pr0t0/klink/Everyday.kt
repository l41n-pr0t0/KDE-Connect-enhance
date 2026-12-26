package io.github.l41n_pr0t0.klink

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.Ringtone
import android.media.RingtoneManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Log
import android.webkit.MimeTypeMap
import java.io.File

/**
 * Phase 2 on the phone's side of the core: battery out, and what to do with the clipboard,
 * files, text, links and ring requests that computers send.
 */
class Everyday(private val context: Context, private val downloads: File) {
    private val nm = context.getSystemService(NotificationManager::class.java)
    private var lastBattery = ""
    private val words get() = context.localized()

    init {
        nm.createNotificationChannel(NotificationChannel(CHANNEL_RECEIVED, words.getString(R.string.channel_received), NotificationManager.IMPORTANCE_DEFAULT))
        nm.createNotificationChannel(NotificationChannel(CHANNEL_QUIET, words.getString(R.string.channel_received_quiet), NotificationManager.IMPORTANCE_LOW))
        nm.createNotificationChannel(NotificationChannel(CHANNEL_FIND, words.getString(R.string.find_my_phone), NotificationManager.IMPORTANCE_HIGH))
    }

    // ---- battery ---------------------------------------------------------------------------

    private val batteryReceiver = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
            if (level < 0 || scale <= 0) return
            val plugged = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0
            val line = "battery ${level * 100 / scale} ${if (plugged) 1 else 0}"
            if (line != lastBattery) { lastBattery = line; Link.send(line) }
        }
    }

    fun start() = context.registerReceiver(batteryReceiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED))

    fun stop() {
        context.unregisterReceiver(batteryReceiver)
        stopRinging()
    }

    /** The core keeps no battery state: say it again to a computer that just connected. */
    fun resendBattery() { if (lastBattery.isNotEmpty()) Link.send(lastBattery) }

    // ---- events ----------------------------------------------------------------------------

    fun on(e: Event) {
        when (e) {
            is Event.Clipboard -> main { Clips.setText(context, e.text, e.html) }
            is Event.ClipImage -> main { Clips.setImage(context, File(e.path)) }
            is Event.SharedText -> main {
                Clips.setText(context, e.text)
                notify(e.text.hashCode(), words.getString(R.string.text_copied), e.text, null)
            }
            is Event.SharedUrl -> {
                val view = Intent(Intent.ACTION_VIEW, Uri.parse(e.url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                notify(e.url.hashCode(), words.getString(R.string.link_received), e.url, view)
            }
            is Event.FileReceived -> received(e.id, File(e.path))
            is Event.FileFailed -> failed(e)
            is Event.FindMyPhone -> main { ring(e.id, Send.paired.find { it.id == e.id }?.name) }
            else -> {}
        }
    }

    /**
     * The core writes into the app's own folder; from there the file moves to the folder the user
     * chose, or, on Android 10+, to the public Downloads/Knit (keeping a shared folder's tree), so other apps and the Files app see it.
     */
    private fun received(device: String, file: File) {
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
        // shortcut: Android 8 and 9 keep received files in the app's folder (no MediaStore Downloads); upgrade if those phones matter.
        val inside = file.parentFile?.relativeTo(downloads)?.path.orEmpty()
        val chosen = Received.folder()
        val there = chosen?.let { runCatching { Received.put(context, it, inside, file, mime) }.onFailure { e -> Log.w("Knit", "cannot use the chosen folder", e) }.getOrNull() }
        val uri = there ?: if (Build.VERSION.SDK_INT >= 29) publish(file, inside, mime) else null
        val missing = if (chosen != null && there == null) words.getString(R.string.folder_missing, Received.name(chosen), Received.USUAL) else null
        val view = Intent(Intent.ACTION_VIEW).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .also { if (uri != null) it.setDataAndType(uri, mime) }
        notify(file.path.hashCode(), words.getString(R.string.file_received, file.name), missing, view.takeIf { uri != null }, device)
    }

    private var failures = 0
    private var failedAt = 0L

    /** One notification each way: files that fail together (a lost connection) are counted, not listed. */
    private fun failed(e: Event.FileFailed) {
        val now = System.currentTimeMillis()
        failures = if (now - failedAt < 5000) failures + 1 else 1
        failedAt = now
        val what = if (failures == 1) e.name else words.resources.getQuantityString(R.plurals.file_count, failures, failures)
        notify(if (e.sending) NOTIFY_SEND_FAILED else NOTIFY_RECEIVE_FAILED,
            words.getString(if (e.sending) R.string.send_failed else R.string.receive_failed, what), failureText(words, e.code), null)
    }

    private fun publish(file: File, inside: String, mime: String): Uri? {
        val folder = if (inside.isEmpty()) "" else "/$inside"
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, file.name)
            put(MediaStore.Downloads.MIME_TYPE, mime)
            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/Knit$folder")
        }
        val resolver = context.contentResolver
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return null
        return try {
            resolver.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out) } }
            file.delete()
            uri
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            null // the file stays in the app's folder
        }
    }

    // ---- find my phone ---------------------------------------------------------------------

    private var ringtone: Ringtone? = null
    private var volumeBefore = -1
    private val handler = Handler(Looper.getMainLooper())

    /** Rings loudly on the alarm stream, through silent mode, until Found it or two minutes. */
    private var ringingFor: String? = null

    private fun ring(device: String, name: String?) {
        ringingFor = device
        stopRinging()
        val audio = context.getSystemService(AudioManager::class.java)
        volumeBefore = audio.getStreamVolume(AudioManager.STREAM_ALARM)
        audio.setStreamVolume(AudioManager.STREAM_ALARM, audio.getStreamMaxVolume(AudioManager.STREAM_ALARM), 0)
        val uri = Opt.string(device, "find_ringtone")?.let(android.net.Uri::parse)
            ?: RingtoneManager.getActualDefaultRingtoneUri(context, RingtoneManager.TYPE_RINGTONE)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
        ringtone = RingtoneManager.getRingtone(context, uri)?.apply {
            audioAttributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build()
            if (Build.VERSION.SDK_INT >= 28) isLooping = true
            play()
        }
        if (Opt.bool(device, "find_flash", false)) flash(true)
        val found = PendingIntent.getBroadcast(context, 0, Intent(context, FoundReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
        val screen = PendingIntent.getActivity(context, 1, Intent(context, FindActivity::class.java).putExtra("name", name)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        nm.notify(
            NOTIFY_FIND,
            Notification.Builder(context, CHANNEL_FIND)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(words.getString(R.string.found_it))
                // Its own group and an alarm: not bundled with "Received" notifications.
                .setGroup(CHANNEL_FIND)
                .setCategory(Notification.CATEGORY_ALARM)
                .setOngoing(true)
                .setContentIntent(screen)
                .setFullScreenIntent(screen, true)
                .setDeleteIntent(found)
                .addAction(Notification.Action.Builder(null, words.getString(R.string.found_it), found).build())
                .build(),
        )
        // With Knit in front Android shows the full-screen intent as a heads-up: open the screen directly.
        try { screen.send() } catch (_: PendingIntent.CanceledException) {}
        ringing.value = true
        handler.postDelayed(::stopRinging, 120_000)
    }

    /** Blinks the flashlight while ringing; stopRinging's removeCallbacks ends it. */
    private fun flash(on: Boolean) {
        val camera = context.getSystemService(android.hardware.camera2.CameraManager::class.java)
        val torch = camera.cameraIdList.firstOrNull {
            camera.getCameraCharacteristics(it).get(android.hardware.camera2.CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
        } ?: return
        runCatching { camera.setTorchMode(torch, on) }
        handler.postDelayed({ flash(!on) }, 500)
    }

    fun stopRinging() {
        ringing.value = false
        handler.removeCallbacksAndMessages(null)
        if (Opt.bool(ringingFor, "find_flash", false)) runCatching {
            val camera = context.getSystemService(android.hardware.camera2.CameraManager::class.java)
            camera.cameraIdList.forEach { camera.setTorchMode(it, false) }
        }
        ringtone?.stop()
        ringtone = null
        if (volumeBefore >= 0) {
            context.getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, volumeBefore, 0)
            volumeBefore = -1
        }
        nm.cancel(NOTIFY_FIND)
    }

    // ---- helpers ---------------------------------------------------------------------------

    private fun notify(id: Int, title: String, text: String?, open: Intent?, device: String? = null) {
        // "Sound when a file arrives" off: the same notification on a channel without sound.
        val b = Notification.Builder(context, if (Opt.bool(device, "share_sound", true)) CHANNEL_RECEIVED else CHANNEL_QUIET)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setAutoCancel(true)
        if (text != null) b.setContentText(text)
        if (open != null) b.setContentIntent(PendingIntent.getActivity(context, id, open, PendingIntent.FLAG_IMMUTABLE))
        nm.notify(id, b.build())
    }

    private fun main(block: () -> Unit) = handler.post(block)

    companion object {
        const val CHANNEL_RECEIVED = "received"
        const val CHANNEL_QUIET = "received-quiet"
        const val CHANNEL_FIND = "find"
        const val NOTIFY_FIND = 2
        const val NOTIFY_SEND_FAILED = 3
        const val NOTIFY_RECEIVE_FAILED = 4
        /** The running instance, for [FoundReceiver]. */
        @Volatile var current: Everyday? = null
        /** True while ringing; the Find my phone screen closes when it goes false. */
        val ringing = kotlinx.coroutines.flow.MutableStateFlow(false)
    }
}

/** "Found it" on the ringing notification. */
class FoundReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) { Everyday.current?.stopRinging() }
}
