package io.github.l41n_pr0t0.klink

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import java.util.Locale
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray

/**
 * Phase 3 (ADR-044): controlling the computer from the phone. Remote input, Type and send,
 * Presentation, Drawing tablet, Game controller, TV remote, Run command. The screens are in
 * ControlScreens.kt and ControlCommands.kt; everything here is the core's command lines.
 */
object Control {
    /** The computer's commands, from `commands <device> can-add=… [json]`. */
    private val commandsState = MutableStateFlow<Map<String, List<RunCommand>>>(emptyMap())
    val commands: StateFlow<Map<String, List<RunCommand>>> = commandsState

    fun start(context: Context) {}

    fun onLine(line: String) {
        parseCommands(line)?.let { (id, list) -> commandsState.value = commandsState.value + (id to list) }
    }

    fun stop() {}

    @Composable
    fun Tiles(d: Device) {
        val context = LocalContext.current
        fun open(mode: String) = context.startActivity(
            Intent(context, ControlActivity::class.java).putExtra("mode", mode).putExtra("device", d.id).putExtra("name", d.name),
        )
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            for (row in TILES.chunked(2)) {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    for ((mode, label) in row) Tile(label, enabled = d.reachable, modifier = Modifier.weight(1f)) { open(mode) }
                    if (row.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    }

    private val TILES = listOf(
        "touchpad" to "Touchpad",
        "type" to "Type",
        "present" to "Present",
        "draw" to "Draw",
        "gamepad" to "Gamepad",
        "tv" to "TV remote",
        "commands" to "Commands",
    )
}

/** One of the computer's commands. [biometric]: the computer asks for a fingerprint or PIN first. */
data class RunCommand(val key: String, val name: String, val command: String, val biometric: Boolean)

fun parseCommands(line: String): Pair<String, List<RunCommand>>? {
    if (!line.startsWith("commands ")) return null
    val id = line.split(' ').getOrNull(1) ?: return null
    val json = line.substring(line.indexOf('[').takeIf { it >= 0 } ?: return null)
    return try {
        val a = JSONArray(json)
        id to (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            RunCommand(o.optString("key"), o.optString("name"), o.optString("command"), o.optBoolean("biometric"))
        }
    } catch (_: Exception) { null }
}

/** A number for a command line: no exponent, no locale comma, at most three decimals. */
fun num(v: Float): String = String.format(Locale.ROOT, "%.3f", v).trimEnd('0').trimEnd('.').let { if (it == "-0") "0" else it }

fun mouseMove(id: String, dx: Float, dy: Float) = "mouse $id move ${num(dx)} ${num(dy)}"

fun mouseScroll(id: String, dx: Float, dy: Float) = "mouse $id scroll ${num(dx)} ${num(dy)}"

/** Typed text as command lines: `type` per line, Enter between lines. */
fun typeLines(id: String, text: String): List<String> =
    text.split('\n').flatMapIndexed { i, part ->
        listOfNotNull("key $id enter".takeIf { i > 0 }, part.takeIf { it.isNotEmpty() }?.let { "type $id $it" })
    }

/** The changed game controller fields as one `gamepad` line, or null when nothing changed. */
fun gamepadLine(id: String, changed: Map<String, Float>): String? =
    if (changed.isEmpty()) null else "gamepad $id " + changed.entries.joinToString(" ") { "${it.key}=${num(it.value)}" }
