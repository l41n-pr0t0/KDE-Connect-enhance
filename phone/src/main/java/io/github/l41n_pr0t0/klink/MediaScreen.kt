package io.github.l41n_pr0t0.klink

import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFormat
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
 * the USB actions it offers (mirror, camera, the phone's sound there, Wi-Fi mirroring). The
 * screen is MediaScreenUi.kt; lyrics are MediaScreenLyrics.kt.
 */
object MediaScreen {
    private var app: Context? = null
    private var pipe: File? = null

    private val playersState = MutableStateFlow<Map<String, Player>>(emptyMap())
    /** The computer's players, by name. */
    val players: StateFlow<Map<String, Player>> = playersState
    private val sinksState = MutableStateFlow<Map<String, Sink>>(emptyMap())
    /** The computer's sound outputs, by name. */
    val sinks: StateFlow<Map<String, Sink>> = sinksState
    private val usbState = MutableStateFlow(Usb())
    val usb: StateFlow<Usb> = usbState
    private val soundHereState = MutableStateFlow(false)
    /** The computer's sound is playing on this phone. */
    val soundHere: StateFlow<Boolean> = soundHereState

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
                playersState.update { all -> all + (p.name to p.copy(artFile = all[p.name]?.artFile?.takeIf { _ -> all[p.name]?.artUrl == p.artUrl })) }
            }
            "mpris-players" -> {
                val names = runCatching { JSONArray(rest.substringAfter(' ')).let { a -> (0 until a.length()).map(a::getString) } }.getOrNull() ?: return
                playersState.update { all -> all.filterKeys { it in names } }
                val id = rest.substringBefore(' ')
                names.forEach { Link.send("mpris $id status $it") }
            }
            "mpris-art" -> {
                val (player, url, path) = quoted(rest).takeIf { it.size == 3 } ?: return
                playersState.update { all -> all[player]?.takeIf { it.artUrl == url }?.let { all + (player to it.copy(artFile = path)) } ?: all }
            }
            "volume-sink" -> parseSink(rest)?.let { s -> sinksState.update { it + (s.name to s) } }
            "volume-sinks" -> {
                val names = runCatching { JSONArray(rest.substringAfter(' ')).let { a -> (0 until a.length()).map(a::getString) } }.getOrNull() ?: return
                sinksState.update { all -> all.filterKeys { it in names } }
            }
            "usb-state" -> {
                val f = fields(rest)
                usbState.value = Usb(f["usb"] == "true", f["mirroring"] == "true", f["wifi"] == "true")
                if (f["adb-wifi"] == "true") enableWirelessDebugging()
            }
            "sound" -> {
                val f = fields(rest)
                if (f["playing"] == "true") play(f["rate"]?.toIntOrNull() ?: 48000, f["channels"]?.toIntOrNull() ?: 2)
                else soundHereState.value = false
            }
            "disconnected" -> { usbState.value = Usb(); soundHereState.value = false }
        }
    }

    fun stop() {}

    /** Asks the computer; the sound buttons stop the other direction first (both would echo). */
    fun usbAction(id: String, action: String) {
        if (action == "wifi") enableWirelessDebugging()
        if (action == "audio" && soundHere.value) Link.send("sound-here $id stop")
        Link.send("usb-action $id $action")
    }

    fun soundHere(id: String, on: Boolean) {
        if (on && usb.value.mirroring) Link.send("usb-action $id stop")
        Link.send("sound-here $id ${if (on) "phone" else "stop"}")
    }

    // ---- the computer's sound, played here ---------------------------------------------------

    /** Plays raw s16le PCM from the pipe until the computer stops (end of stream). */
    private fun play(rate: Int, channels: Int) {
        val file = pipe ?: return
        if (soundHereState.value) return
        soundHereState.value = true
        Thread({
            try { FileInputStream(file).use { playStream(DataInputStream(it), rate, channels) } } catch (_: IOException) {}
            soundHereState.value = false
        }, "SoundHere").start()
    }

    private fun playStream(data: DataInputStream, rate: Int, channels: Int) {
        val mask = if (channels == 1) AudioFormat.CHANNEL_OUT_MONO else AudioFormat.CHANNEL_OUT_STEREO
        val chunk = rate / 50 * 2 * channels // 20 ms
        val size = maxOf(AudioTrack.getMinBufferSize(rate, mask, AudioFormat.ENCODING_PCM_16BIT), chunk * 4)
        // At most 60 ms queued: a Wi-Fi burst must not build up delay (Android 12+ can start early).
        val maxQueued = if (Build.VERSION.SDK_INT >= 31) rate * 60 / 1000L else Long.MAX_VALUE
        val track = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setChannelMask(mask).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
            .setBufferSizeInBytes(size)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .build()
        val buf = ByteArray(chunk)
        var written = 0L
        try {
            if (Build.VERSION.SDK_INT >= 31) track.startThresholdInFrames = chunk / (2 * channels)
            track.play()
            while (true) {
                data.readFully(buf)
                val queued = written - (track.playbackHeadPosition.toLong() and 0xffffffffL)
                if (queued > maxQueued) continue
                written += track.write(buf, 0, buf.size, AudioTrack.WRITE_NON_BLOCKING) / (2 * channels)
            }
        } catch (_: IOException) {
            // The computer stopped, or the link went.
        } finally {
            track.release()
        }
    }

    /** Android 11+ Wireless debugging, which a restart turns off. Works once the computer has granted
     *  WRITE_SECURE_SETTINGS over the cable; until then the computer says to plug in once. */
    private fun enableWirelessDebugging() {
        val c = app ?: return
        if (Build.VERSION.SDK_INT < 30) return
        try { Settings.Global.putInt(c.contentResolver, "adb_wifi_enabled", 1) } catch (_: SecurityException) {}
    }

    // ---- device page ---------------------------------------------------------------------------

    @Composable
    fun Tiles(d: Device) {
        val context = LocalContext.current
        val usb by usb.collectAsState()
        val here by soundHere.collectAsState()
        val tiles = buildList<Pair<String, () -> Unit>> {
            add("Media" to { context.startActivity(Intent(context, MediaScreenActivity::class.java).putExtra("device", d.id)) })
            when {
                usb.mirroring -> add("Stop mirroring" to { usbAction(d.id, "stop") })
                else -> {
                    if (usb.usb) { add("Mirror" to { usbAction(d.id, "mirror") }); add("Camera" to { usbAction(d.id, "camera") }) }
                    if (usb.wifi) add("Wi-Fi mirror" to { usbAction(d.id, "wifi") })
                    if (usb.usb || usb.wifi) add("Sound on computer" to { usbAction(d.id, "audio") })
                }
            }
            add((if (here) "Stop sound" else "Sound on phone") to { soundHere(d.id, !here) })
        }
        Column(Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            for (row in tiles.chunked(2)) {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    for ((label, onClick) in row) Tile(label, enabled = d.reachable, modifier = Modifier.weight(1f), onClick = onClick)
                    if (row.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}

data class Usb(val usb: Boolean = false, val mirroring: Boolean = false, val wifi: Boolean = false)

/** One of the computer's media players, as `mpris <device> "<name>" playing=… …` says. [at] is when it was said. */
data class Player(
    val device: String, val name: String, val playing: Boolean, val title: String, val artist: String, val album: String,
    val positionMs: Long, val lengthMs: Long, val volume: Int, val artUrl: String, val at: Long, val artFile: String? = null,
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
    )
}

/** `<device> "<sink>" volume=… max=… muted=… default=… description=…`. */
fun parseSink(rest: String): Sink? {
    val m = QUOTE.find(rest) ?: return null
    val f = fields(rest.substring(m.range.last + 1))
    return Sink(unq(m.value), f["volume"]?.toIntOrNull() ?: 0, f["max"]?.toIntOrNull() ?: 0, f["muted"] == "true", f["default"] == "true", f["description"].orEmpty())
}
