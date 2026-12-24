package io.github.l41n_pr0t0.klink

import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Build
import android.provider.Settings
import android.system.Os
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import java.io.DataInputStream
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONArray

/**
 * Phase 5 (ADR-044): the computer's media (players, lyrics, volume), its sound played here, and
 * the USB actions it offers (mirror, camera, the phone's sound there, Wi-Fi mirroring). Each
 * computer has its own (ADR-056): what one says never changes what another shows. The
 * screen is MediaScreenUi.kt; lyrics are MediaScreenLyrics.kt.
 */
object MediaScreen {
    private var app: Context? = null
    private var pipe: File? = null

    private val playersState = MutableStateFlow<Map<Pair<String, String>, Player>>(emptyMap())
    /** The computers' players, by computer and name. */
    val players: StateFlow<Map<Pair<String, String>, Player>> = playersState
    private val sinksState = MutableStateFlow<Map<Pair<String, String>, Sink>>(emptyMap())
    /** The computers' sound outputs, by computer and name. */
    val sinks: StateFlow<Map<Pair<String, String>, Sink>> = sinksState
    private val usbState = MutableStateFlow<Map<String, Usb>>(emptyMap())
    /** What each computer can mirror; none: it cannot, or has not said. */
    val usb: StateFlow<Map<String, Usb>> = usbState
    private val soundHereState = MutableStateFlow<String?>(null)
    /** The computer whose sound plays on this phone, if any (one at a time). */
    val soundHere: StateFlow<String?> = soundHereState

    /** A computer's default sound output, else its first. */
    fun sinkOf(all: Map<Pair<String, String>, Sink>, id: String): Sink? =
        all.filterKeys { it.first == id }.values.let { mine -> mine.firstOrNull { it.default } ?: mine.firstOrNull() }

    fun start(context: Context) {
        app = context.applicationContext
        // The core (same process) keeps album art under XDG_CACHE_HOME.
        Os.setenv("XDG_CACHE_HOME", context.cacheDir.path, true)
        pipe = File(context.cacheDir, "sound.pcm").also { f ->
            f.delete()
            runCatching { Os.mkfifo(f.path, "600".toInt(8)) }
        }
    }

    fun onLine(line: String) {
        val (w, rest) = line.split(' ', limit = 2).let { it[0] to it.getOrElse(1) { "" } }
        when (w) {
            "link-up" -> pipe?.let { Link.send("sound-pipe ${it.path}") }
            "mpris" -> parsePlayer(rest)?.let { p ->
                playersState.update { all ->
                    val key = p.device to p.name
                    all + (key to p.copy(artFile = all[key]?.takeIf { it.artUrl == p.artUrl }?.artFile))
                }
            }
            "mpris-players" -> {
                val names = runCatching { JSONArray(rest.substringAfter(' ')).let { a -> (0 until a.length()).map(a::getString) } }.getOrNull() ?: return
                val id = rest.substringBefore(' ')
                playersState.update { all -> all.filterKeys { it.first != id || it.second in names } }
                names.forEach { Link.send("mpris $id status $it") }
            }
            "mpris-art" -> {
                val (player, url, path) = quoted(rest).takeIf { it.size == 3 } ?: return
                val key = rest.substringBefore(' ') to player
                playersState.update { all -> all[key]?.takeIf { it.artUrl == url }?.let { all + (key to it.copy(artFile = path)) } ?: all }
            }
            "volume-sink" -> parseSink(rest)?.let { s -> sinksState.update { it + ((rest.substringBefore(' ') to s.name) to s) } }
            "volume-sinks" -> {
                val names = runCatching { JSONArray(rest.substringAfter(' ')).let { a -> (0 until a.length()).map(a::getString) } }.getOrNull() ?: return
                val id = rest.substringBefore(' ')
                sinksState.update { all -> all.filterKeys { it.first != id || it.second in names } }
            }
            "usb-state" -> {
                val f = fields(rest)
                usbState.update { it + (rest.substringBefore(' ') to Usb(f["usb"] == "true", f["mirroring"] == "true", f["wifi"] == "true")) }
                if (f["adb-wifi"] == "true") enableWirelessDebugging()
            }
            "sound" -> {
                val f = fields(rest)
                val id = rest.substringBefore(' ')
                if (f["playing"] == "true") play(id, f["rate"]?.toIntOrNull() ?: 48000, f["channels"]?.toIntOrNull() ?: 2)
                else soundHereState.compareAndSet(id, null)
            }
            "disconnected" -> {
                val id = rest.substringBefore(' ')
                usbState.update { it - id }
                soundHereState.compareAndSet(id, null)
            }
        }
    }

    fun stop() {}

    /** Asks the computer; the sound buttons stop the other direction first (both would echo). */
    fun usbAction(id: String, action: String) {
        if (action == "wifi" || action == "camera" && usb.value[id]?.usb != true) enableWirelessDebugging()
        if (action == "audio" && soundHere.value == id) Link.send("sound-here $id stop")
        Link.send("usb-action $id $action")
    }

    private val bothState = MutableStateFlow(false)
    /** The computer plays its sound too, held back [delayMs] to match this phone. */
    val soundBoth: StateFlow<Boolean> = bothState

    /** How loud [playStream] plays while [PhoneSoundService] shares this phone's sound too; null: as media. */
    @Volatile var gain: Float? = null

    fun soundHere(id: String, on: Boolean, delayMs: Int? = null) {
        if (on && usb.value[id]?.mirroring == true) Link.send("usb-action $id stop")
        // One computer at a time: the other one gets its own sound back.
        if (on) soundHere.value?.takeIf { it != id }?.let { Link.send("sound-here $it stop") }
        bothState.value = on && delayMs != null
        Link.send("sound-here $id ${if (!on) "stop" else if (delayMs != null) "both $delayMs" else "phone"}")
    }

    /** A new stream came while one plays (a switch to or from Both): read on when this one ends. */
    private var again = false
    private var reading = false

    // ---- the computer's sound, played here ---------------------------------------------------

    /** Plays raw s16le PCM from the pipe until the computer stops (end of stream). */
    private fun play(id: String, rate: Int, channels: Int) {
        val file = pipe ?: return
        synchronized(this) {
            soundHereState.value = id
            if (reading) { again = true; return }
            reading = true
        }
        Thread({
            while (true) {
                try { FileInputStream(file).use { playStream(DataInputStream(it), rate, channels) } } catch (_: IOException) {}
                synchronized(this) {
                    if (!again) { reading = false; soundHereState.value = null }
                    else again = false
                    if (!reading) return@Thread
                }
            }
        }, "SoundHere").start()
    }

    private fun playStream(data: DataInputStream, rate: Int, channels: Int) {
        val mask = if (channels == 1) AudioFormat.CHANNEL_OUT_MONO else AudioFormat.CHANNEL_OUT_STEREO
        val chunk = rate / 50 * 2 * channels // 20 ms
        val size = maxOf(AudioTrack.getMinBufferSize(rate, mask, AudioFormat.ENCODING_PCM_16BIT), chunk * 4)
        // At most 60 ms queued: a Wi-Fi burst must not build up delay (Android 12+ can start early).
        val maxQueued = if (Build.VERSION.SDK_INT >= 31) rate * 60 / 1000L else Long.MAX_VALUE
        // While this phone's sound is shared too its media stream is muted and captured: this must be
        // neither, so it plays as an alarm would, at the media volume (gain) and on the media output.
        val shared = gain != null
        val attributes = AudioAttributes.Builder().setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .setUsage(if (shared) AudioAttributes.USAGE_ALARM else AudioAttributes.USAGE_MEDIA)
        if (shared && Build.VERSION.SDK_INT >= 29) attributes.setAllowedCapturePolicy(AudioAttributes.ALLOW_CAPTURE_BY_NONE)
        val track = AudioTrack.Builder()
            .setAudioAttributes(attributes.build())
            .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setChannelMask(mask).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
            .setBufferSizeInBytes(size)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .build()
        val buf = ByteArray(chunk)
        var written = 0L
        var chunks = 0
        try {
            if (Build.VERSION.SDK_INT >= 31) track.startThresholdInFrames = chunk / (2 * channels)
            track.play()
            while (true) {
                data.readFully(buf)
                if (shared) {
                    gain?.let { track.setVolume(it) }
                    if (chunks++ % 50 == 0) track.preferredDevice = mediaOutput() // headphones may come and go
                }
                val queued = written - (track.playbackHeadPosition.toLong() and 0xffffffffL)
                // Behind after a Wi-Fi burst: catch up 2.5 ms per chunk, not a whole chunk at once (a click).
                val skip = if (queued > maxQueued) rate / 400 * 2 * channels else 0
                written += track.write(buf, skip, buf.size - skip, AudioTrack.WRITE_NON_BLOCKING) / (2 * channels)
            }
        } catch (_: IOException) {
            // The computer stopped, or the link went.
        } finally {
            track.release()
        }
    }

    /** Where media plays now: an alarm would also use the speaker beside headphones. */
    fun mediaOutput(): AudioDeviceInfo? {
        val audio = app?.getSystemService(AudioManager::class.java) ?: return null
        if (Build.VERSION.SDK_INT >= 33) {
            val media = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build()
            return audio.getAudioDevicesForAttributes(media).firstOrNull()
        }
        val all = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        return MEDIA_OUTPUTS.firstNotNullOfOrNull { type -> all.firstOrNull { it.type == type } }
    }

    private val MEDIA_OUTPUTS = listOf(
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
    )

    /** Android 11+ Wireless debugging, which a restart turns off. Works once the computer has granted
     *  WRITE_SECURE_SETTINGS over the cable; until then the computer says to plug in once. */
    private fun enableWirelessDebugging() {
        val c = app ?: return
        if (Build.VERSION.SDK_INT < 30) return
        try { Settings.Global.putInt(c.contentResolver, "adb_wifi_enabled", 1) } catch (_: SecurityException) {}
    }
}

data class Usb(val usb: Boolean = false, val mirroring: Boolean = false, val wifi: Boolean = false)

/** One of the computer's media players, as `mpris <device> "<name>" playing=… …` says. [at] is when it was said. */
data class Player(
    val device: String, val name: String, val playing: Boolean, val title: String, val artist: String, val album: String,
    val positionMs: Long, val lengthMs: Long, val volume: Int, val artUrl: String, val at: Long, val artFile: String? = null,
    val loop: String = "None", val shuffle: Boolean = false, val canLoop: Boolean = false, val canShuffle: Boolean = false,
) {
    /** Where playback is now, counting time since the line came. */
    fun positionNow(now: Long): Long = if (playing) (positionMs + now - at).coerceAtMost(if (lengthMs > 0) lengthMs else Long.MAX_VALUE) else positionMs
}

data class Sink(val name: String, val volume: Int, val max: Int, val muted: Boolean, val default: Boolean, val description: String)

private val FIELD = Regex("""([a-z-]+)=("(?:\\.|[^"\\])*"|\S*)""")
private val QUOTE = Regex(""""(?:\\.|[^"\\])*"""")

private fun unq(s: String) = if (s.startsWith('"')) runCatching { JSONArray("[$s]").getString(0) }.getOrDefault(s) else s

/** `key=value` fields; quoted values are JSON strings. */
fun fields(s: String): Map<String, String> = FIELD.findAll(s).associate { it.groupValues[1] to unq(it.groupValues[2]) }

private fun quoted(s: String) = QUOTE.findAll(s).map { unq(it.value) }.toList()

/** `<device> "<player>" playing=… title=… …`. */
fun parsePlayer(rest: String, now: Long = System.currentTimeMillis()): Player? {
    val device = rest.substringBefore(' ')
    val name = QUOTE.find(rest)?.value?.let(::unq) ?: return null
    val f = fields(rest.substringAfter(' ').substringAfter(QUOTE.find(rest)!!.value))
    return Player(
        device, name, f["playing"] == "true", f["title"].orEmpty(), f["artist"].orEmpty(), f["album"].orEmpty(),
        f["pos"]?.toLongOrNull() ?: 0, f["length"]?.toLongOrNull() ?: 0, f["volume"]?.toIntOrNull() ?: 0, f["art"].orEmpty(), now,
        loop = f["loop"].orEmpty().ifEmpty { "None" }, shuffle = f["shuffle"] == "true",
        canLoop = f["can-loop"] == "true", canShuffle = f["can-shuffle"] == "true",
    )
}

/** `<device> "<sink>" volume=… max=… muted=… default=… description=…`. */
fun parseSink(rest: String): Sink? {
    val m = QUOTE.find(rest) ?: return null
    val f = fields(rest.substring(m.range.last + 1))
    return Sink(unq(m.value), f["volume"]?.toIntOrNull() ?: 0, f["max"]?.toIntOrNull() ?: 0, f["muted"] == "true", f["default"] == "true", f["description"].orEmpty())
}
