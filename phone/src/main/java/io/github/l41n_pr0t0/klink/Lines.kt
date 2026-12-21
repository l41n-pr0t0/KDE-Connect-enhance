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
    data object End : Event
    data class PairRequest(val id: String, val key: String, val name: String) : Event
    data class PairRequested(val id: String, val key: String) : Event
    data class Ping(val id: String, val message: String) : Event
    data class Other(val line: String) : Event
}

private val NAME = Regex("""name=("(?:\\.|[^"\\])*")""")
private val KEY = Regex("""key=(\S+)""")
private val BATTERY = Regex("""battery=(\d+)""")

/** A JSON string literal, as the core quotes names and messages. */
private fun unquote(s: String): String = JSONArray("[$s]").getString(0)

fun parseEvent(line: String): Event {
    val w = line.split(' ')
    fun name() = NAME.find(line)?.let { unquote(it.groupValues[1]) } ?: ""
    fun key() = KEY.find(line)?.groupValues?.get(1) ?: ""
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
        "end" -> Event.End
        "pair-request" -> Event.PairRequest(w.getOrElse(1) { "" }, key(), name())
        "pair-requested" -> Event.PairRequested(w.getOrElse(1) { "" }, key())
        "ping" -> Event.Ping(w.getOrElse(1) { "" }, line.substringAfter(' ').substringAfter(' ', "").let { if (it.startsWith('"')) unquote(it) else it })
        else -> Event.Other(line)
    }
}
