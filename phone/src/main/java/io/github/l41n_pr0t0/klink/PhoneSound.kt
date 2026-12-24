package io.github.l41n_pr0t0.klink

import android.app.Notification
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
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
 *
 * With a `delay` it is for Both (ADR-056): the computer's sound, this phone's now part of it, comes
 * back here in time with the computer, and MediaScreen plays it past the muted media stream.
 */
class PhoneSoundService : Service() {
    @Volatile private var running = false
    private var muted = false
    private var projection: MediaProjection? = null
    /** For Both: the computer, and how far it is held back. */
    private var both: Pair<String, Int>? = null
    private var level = 0
    private val volumeKeys = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (both == null || intent.getIntExtra("android.media.EXTRA_VOLUME_STREAM_TYPE", -1) != AudioManager.STREAM_MUSIC) return
            val now = intent.getIntExtra("android.media.EXTRA_VOLUME_STREAM_VALUE", 0)
            // The mute itself may be told as 0; the user gets there from 1.
            if (now > 0 || intent.getIntExtra("android.media.EXTRA_PREV_VOLUME_STREAM_VALUE", -1) == 1) level = now
            mute() // the up key takes the mute away
            setGain()
        }
    }

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP || Build.VERSION.SDK_INT < 29) { stop(); return START_NOT_STICKY }
        val device = intent?.getStringExtra("device")
        @Suppress("DEPRECATION")
        val data = intent?.getParcelableExtra<Intent>("data")
        if (device == null || data == null) { stop(); return START_NOT_STICKY }
        both = intent.getIntExtra("delay", -1).takeIf { it >= 0 }?.let { device to it }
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
        level = audio.getStreamVolume(AudioManager.STREAM_MUSIC)
        mute()
        // The core opens the pipe to read once asked; opening it to write waits for that.
        Link.send("sound-send $device ${pipe.path} $RATE 2")
        both?.let { (id, delay) ->
            setGain()
            androidx.core.content.ContextCompat.registerReceiver(
                this, volumeKeys, IntentFilter("android.media.VOLUME_CHANGED_ACTION"), androidx.core.content.ContextCompat.RECEIVER_EXPORTED,
            )
            MediaScreen.soundHere(id, true, delay)
        }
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

    private val audio get() = getSystemService(AudioManager::class.java)

    private fun mute() {
        if (audio.isStreamMute(AudioManager.STREAM_MUSIC)) return
        audio.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_MUTE, 0)
        muted = true
    }

    private fun unmute() {
        if (!muted) return
        muted = false
        audio.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_UNMUTE, 0)
    }

    /** The media volume as a gain on the alarm stream, whose own volume is the user's and stays. */
    private fun setGain() {
        val output = MediaScreen.mediaOutput()?.type ?: AudioDeviceInfo.TYPE_BUILTIN_SPEAKER
        fun db(stream: Int, volume: Int) = audio.getStreamVolumeDb(stream, volume, output)
        MediaScreen.gain = if (level == 0) 0f else runCatching {
            gainOf(db(AudioManager.STREAM_MUSIC, level), db(AudioManager.STREAM_ALARM, audio.getStreamVolume(AudioManager.STREAM_ALARM)))
        }.getOrDefault(1f) // an output Android gives no curve for
    }

    /** Ends what Both needed. If Android ended the capture (its own Stop), the computer's sound goes on on both. */
    private fun endBoth() {
        val (id, delay) = both ?: return
        both = null
        runCatching { unregisterReceiver(volumeKeys) }
        MediaScreen.gain = null
        if (MediaScreen.soundHere.value == id && MediaScreen.soundBoth.value) MediaScreen.soundHere(id, true, Opt.int(id, "sound_delay", delay))
    }

    private fun stop() {
        running = false
        endBoth()
        unmute()
        state.value = null
        projection?.stop()
        projection = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() { running = false; endBoth(); unmute(); state.value = null; super.onDestroy() }

    companion object {
        const val STOP = "stop"
        private const val NOTIFY = 7
        private const val RATE = 48000
        private val state = MutableStateFlow<String?>(null)
        /** The device this phone's sound plays on now, if any. */
        val sending: StateFlow<String?> = state

        fun start(context: Context, device: String, code: Int, data: Intent, bothDelay: Int? = null) = context.startForegroundService(
            Intent(context, PhoneSoundService::class.java).putExtra("device", device).putExtra("code", code).putExtra("data", data).putExtra("delay", bothDelay ?: -1),
        )

        fun stop(context: Context) {
            if (state.value != null) context.startService(Intent(context, PhoneSoundService::class.java).setAction(STOP))
        }
    }
}

/** How much to turn down a stream at [there] dB to sound like one at [wanted] dB; it cannot be turned up. */
fun gainOf(wanted: Float, there: Float): Float =
    if (wanted == Float.NEGATIVE_INFINITY) 0f
    else Math.pow(10.0, (wanted - there) / 20.0).toFloat().coerceIn(0f, 1f)
