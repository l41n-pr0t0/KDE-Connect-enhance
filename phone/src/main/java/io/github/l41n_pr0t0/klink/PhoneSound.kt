package io.github.l41n_pr0t0.klink

import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.system.Os
import androidx.annotation.RequiresApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

/**
 * This phone's sound on the computer: Android 10+ playback capture (what apps play, not the
 * microphone), written as 48 kHz stereo s16le into a named pipe the core sends as one endless
 * payload (`sound-send`). The phone's own media sound is muted meanwhile (the capture is taken
 * before the volume), so it plays on the computer only. Apps that opt out of capture are not heard.
 */
class PhoneSoundService : Service() {
    @Volatile private var running = false
    private var muted = false
    private var projection: MediaProjection? = null

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP || Build.VERSION.SDK_INT < 29) { stop(); return START_NOT_STICKY }
        val device = intent?.getStringExtra("device")
        @Suppress("DEPRECATION")
        val data = intent?.getParcelableExtra<Intent>("data")
        if (device == null || data == null) { stop(); return START_NOT_STICKY }
        val n = Notification.Builder(this, KlinkService.CHANNEL_RUNNING)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(localized().getString(R.string.phone_sound_playing))
            .build()
        startForeground(NOTIFY, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        val mp = getSystemService(MediaProjectionManager::class.java).getMediaProjection(intent.getIntExtra("code", 0), data)
            ?: run { stop(); return START_NOT_STICKY }
        projection = mp
        mp.registerCallback(object : MediaProjection.Callback() { override fun onStop() = stop() }, Handler(Looper.getMainLooper()))
        capture(device, mp)
        return START_NOT_STICKY
    }

    @RequiresApi(29)
    private fun capture(device: String, mp: MediaProjection) {
        val config = AudioPlaybackCaptureConfiguration.Builder(mp)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            .addMatchingUsage(AudioAttributes.USAGE_GAME)
            .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            .build()
        val format = AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(RATE)
            .setChannelMask(AudioFormat.CHANNEL_IN_STEREO).build()
        val chunk = RATE / 50 * 4 // 20 ms
        val record = try {
            AudioRecord.Builder().setAudioFormat(format).setAudioPlaybackCaptureConfig(config)
                .setBufferSizeInBytes(maxOf(chunk * 4, AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_STEREO, AudioFormat.ENCODING_PCM_16BIT)))
                .build()
        } catch (e: SecurityException) { stop(); return }
        val pipe = File(cacheDir, "phone-sound.pcm").apply { delete() }
        runCatching { Os.mkfifo(pipe.path, "600".toInt(8)) }.onFailure { record.release(); stop(); return }
        running = true
        state.value = device
        // Only on the computer: mute the phone's media sound (unmuted again in stop()).
        val audio = getSystemService(android.media.AudioManager::class.java)
        if (!audio.isStreamMute(android.media.AudioManager.STREAM_MUSIC)) {
            audio.adjustStreamVolume(android.media.AudioManager.STREAM_MUSIC, android.media.AudioManager.ADJUST_MUTE, 0)
            muted = true
        }
        // The core opens the pipe to read once asked; opening it to write waits for that.
        Link.send("sound-send $device ${pipe.path} $RATE 2")
        Thread({
            try {
                FileOutputStream(pipe).use { out ->
                    record.startRecording()
                    val buf = ByteArray(chunk)
                    while (running) {
                        val n = record.read(buf, 0, buf.size)
                        if (n > 0) out.write(buf, 0, n)
                    }
                }
            } catch (_: IOException) {
                // The computer went, or stopped reading.
            } finally {
                runCatching { record.stop() }
                record.release()
                Handler(Looper.getMainLooper()).post { stop() }
            }
        }, "PhoneSound").start()
    }

    private fun unmute() {
        if (!muted) return
        muted = false
        getSystemService(android.media.AudioManager::class.java)
            .adjustStreamVolume(android.media.AudioManager.STREAM_MUSIC, android.media.AudioManager.ADJUST_UNMUTE, 0)
    }

    private fun stop() {
        running = false
        unmute()
        state.value = null
        projection?.stop()
        projection = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() { running = false; unmute(); state.value = null; super.onDestroy() }

    companion object {
        const val STOP = "stop"
        private const val NOTIFY = 7
        private const val RATE = 48000
        private val state = MutableStateFlow<String?>(null)
        /** The device this phone's sound plays on now, if any. */
        val sending: StateFlow<String?> = state

        fun start(context: Context, device: String, code: Int, data: Intent) = context.startForegroundService(
            Intent(context, PhoneSoundService::class.java).putExtra("device", device).putExtra("code", code).putExtra("data", data),
        )

        fun stop(context: Context) {
            if (state.value != null) context.startService(Intent(context, PhoneSoundService::class.java).setAction(STOP))
        }
    }
}
