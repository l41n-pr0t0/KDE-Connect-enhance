package io.github.l41n_pr0t0.klink

import org.json.JSONArray

/** A device as `devices` lists it: `device <id> <Paired|NotPaired|…> <reachable|unreachable> v8 name="…"`. */
data class Device(
    val id: String,
    val paired: Boolean,
    val reachable: Boolean,
    val name: String,
    val battery: Int? = null,
)

/** One event line from the core, the ones the app acts on. */
sealed interface Event {
    data class DeviceLine(val device: Device) : Event
    data class Me(val name: String) : Event
    data object End : Event
    data class PairRequest(val id: String, val key: String, val name: String) : Event
    data class PairRequested(val id: String, val key: String) : Event
    data class Ping(val id: String, val message: String) : Event
    data class Clipboard(val id: String, val text: String, val html: String? = null) : Event
    data class ClipImage(val id: String, val path: String) : Event
    data class ClipPrefsEvent(val id: String, val mode: String, val direction: String) : Event
    data class FileReceived(val id: String, val path: String) : Event
    data class SharedText(val id: String, val text: String) : Event
    data class SharedUrl(val id: String, val url: String) : Event
    data class FindMyPhone(val id: String) : Event
    data class NotificationAction(val id: String, val key: String, val action: String) : Event
    data class NotificationReply(val id: String, val key: String, val message: String) : Event
    data class PairFailed(val id: String, val code: String) : Event
    /** A file that was not sent ([sending]) or not received; [code] is one of FAILURES. */
    data class FileFailed(val id: String, val sending: Boolean, val code: String, val name: String) : Event
    /** `connect` (Add device by IP) did not get through to [address]. */
    data class ConnectFailed(val address: String) : Event
    data class Other(val line: String) : Event
}

private val NAME = Regex("""name=("(?:\\.|[^"\\])*")""")
private val HTML = Regex("""html=("(?:\\.|[^"\\])*")""")
private val MODE = Regex("""mode=(\S+)""")
private val DIR = Regex("""direction=(\S+)""")
private val KEY = Regex("""key=(\S+)""")
private val BATTERY = Regex("""battery=(\d+)""")
private val QUOTED = Regex(""""(?:\\.|[^"\\])*"""")

/** A JSON string literal, as the core quotes names and messages. */
private fun unquote(s: String): String = JSONArray("[$s]").getString(0)

fun parseEvent(line: String): Event {
    val w = line.split(' ')
    fun name() = NAME.find(line)?.let { unquote(it.groupValues[1]) } ?: ""
    fun key() = KEY.find(line)?.groupValues?.get(1) ?: ""
    val id = w.getOrElse(1) { "" }
    /** The line's JSON-quoted arguments, in order. */
    val q by lazy { QUOTED.findAll(line).map { unquote(it.value) }.toList() }
    fun q(i: Int) = q.getOrElse(i) { "" }
    return when (w[0]) {
        "device" -> if (w.size >= 4) Event.DeviceLine(
            Device(
                id = w[1],
                paired = w[2] == "Paired",
                reachable = w[3] == "reachable",
                name = name(),
                battery = BATTERY.find(line)?.groupValues?.get(1)?.toInt(),
            )
        ) else Event.Other(line)
        "me" -> Event.Me(name())
        "end" -> Event.End
        "pair-request" -> Event.PairRequest(w.getOrElse(1) { "" }, key(), name())
        "pair-requested" -> Event.PairRequested(w.getOrElse(1) { "" }, key())
        "ping" -> Event.Ping(w.getOrElse(1) { "" }, line.substringAfter(' ').substringAfter(' ', "").let { if (it.startsWith('"')) unquote(it) else it })
        "clipboard" -> Event.Clipboard(id, q(0), HTML.find(line)?.let { unquote(it.groupValues[1]) })
        "clip-image" -> Event.ClipImage(id, q(0))
        "clip-prefs" -> Event.ClipPrefsEvent(
            id,
            MODE.find(line)?.groupValues?.get(1) ?: "auto",
            DIR.find(line)?.groupValues?.get(1) ?: "both",
        )
        "file-received" -> Event.FileReceived(id, q(0))
        "share-text" -> Event.SharedText(id, q(0))
        "share-url" -> Event.SharedUrl(id, q(0))
        "find-my-phone" -> Event.FindMyPhone(id)
        "notification-action" -> Event.NotificationAction(id, q(0), q(1))
        "notification-reply" -> Event.NotificationReply(id, q(0), q(1))
        "pair-failed" -> Event.PairFailed(id, w.getOrElse(2) { "" })
        "send-failed", "file-failed" -> Event.FileFailed(id, w[0] == "send-failed", w.getOrElse(2) { "" }, q(0))
        "error" -> if (id == "connect" && w.size > 2) Event.ConnectFailed(w[2].removeSuffix(":")) else Event.Other(line)
        else -> Event.Other(line)
    }
}
