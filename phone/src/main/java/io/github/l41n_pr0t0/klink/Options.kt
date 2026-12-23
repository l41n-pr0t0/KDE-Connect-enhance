package io.github.l41n_pr0t0.klink

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.media.RingtoneManager
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The per-feature settings (the Settings mock-up's Plugin-* pages), kept per paired computer:
 * each device has its own configuration. Read by the screens that use them.
 */
object Opt {
    private var prefs: SharedPreferences? = null
    fun load(context: Context) { if (prefs == null) prefs = context.applicationContext.getSharedPreferences("options", Context.MODE_PRIVATE) }
    fun bool(device: String?, key: String, default: Boolean) = prefs?.getBoolean("$device/$key", default) ?: default
    fun int(device: String?, key: String, default: Int) = prefs?.getInt("$device/$key", default) ?: default
    fun string(device: String?, key: String) = prefs?.getString("$device/$key", null)
    fun put(device: String, key: String, v: Any?) = prefs?.edit()?.apply {
        val k = "$device/$key"
        when (v) { is Boolean -> putBoolean(k, v); is Int -> putInt(k, v); is String -> putString(k, v); null -> remove(k) }
    }?.apply()
    /** App-wide choices, such as how the Plugins page looks. */
    fun app(key: String, default: Int) = prefs?.getInt(key, default) ?: default
    fun putApp(key: String, v: Int) = prefs?.edit()?.putInt(key, v)?.apply()

    /** Slow, Normal, Fast. */
    val SPEEDS = listOf("Slow", "Normal", "Fast")
    fun pointerFactor(d: String) = listOf(1.0f, 1.6f, 2.4f)[int(d, "touch_speed", 1).coerceIn(0, 2)]
    fun scrollDivisor(d: String) = listOf(12f, 8f, 5f)[int(d, "scroll_speed", 1).coerceIn(0, 2)]
    fun laserFactor(d: String) = listOf(0.6f, 1f, 1.6f)[int(d, "laser_speed", 1).coerceIn(0, 2)]
}

/** Features with a settings page, in the Plugins grid's order. */
val FEATURE_PAGES = setOf("remote-input", "presentation", "drawing", "media", "share", "clipboard", "find")

/** What a plugin does and how to use it, where that is not plain from its name: (what, how). */
private val ABOUT = mapOf(
    "remote-input" to ("Your phone becomes the computer's touchpad and keyboard." to
        "One finger moves the pointer, a tap clicks, two fingers scroll. Keyboard types as you go; Type and send sends a whole text."),
    "presentation" to ("Change slides and point at the screen." to
        "Open the slides on the computer, then Presentation here. Tap Next or use the volume keys; hold the pointer button and tilt the phone to aim."),
    "drawing" to ("Draw on the computer's screen with a finger or a stylus." to
        "Shapes, text and colours are in the toolbar. Two fingers zoom. ⋮ shows the computer's screen here, changes the background and saves the board to Pictures › Knit."),
    "clipboard" to ("Copy on one, paste on the other." to
        "What you copy on the computer is ready to paste here. Android lets Knit read this phone's clipboard only when it is open: tap Clipboard on the computer's page to send it."),
    "find" to ("Rings this phone from the computer, even on silent." to
        "Click Ring in the Knit window on the computer; tap Found it to stop. Ring computer on the device page rings the computer."),
)

@Composable
fun FeatureSettingsPage(device: String, key: String, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val title = Features.all.firstOrNull { it.first == key }?.second ?: return onBack()
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Box(Modifier.padding(start = 8.dp, top = 20.dp, bottom = 8.dp)) { IconButton(Icons.BACK, "Back", onBack) }
        Text(title, color = Fg, fontSize = 40.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.8).sp,
            modifier = Modifier.padding(start = 20.dp, top = 4.dp, bottom = 12.dp))
        ABOUT[key]?.let { (what, how) ->
            Text(what, color = Fg, fontSize = 16.sp, lineHeight = 22.sp, modifier = Modifier.padding(horizontal = 20.dp))
            Text(how, color = Muted, fontSize = 14.sp, lineHeight = 20.sp, modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 16.dp))
        }
        when (key) {
            "remote-input" -> {
                Heading("TOUCHPAD")
                Choice(device, "Speed", "touch_speed", Opt.SPEEDS, 1)
                Switch(device, "Reverse scrolling", "scroll_reverse", false)
                Choice(device, "Scroll speed", "scroll_speed", Opt.SPEEDS, 1)
                Switch(device, "Mouse buttons", "mouse_buttons", true)
                Switch(device, "Drag and drop", "drag", true, "Hold still to grab, then move")
            }
            "presentation" -> {
                Switch(device, "Volume keys change slides", "present_volume_keys", true)
                Choice(device, "Pointer speed", "laser_speed", Opt.SPEEDS, 1)
            }
            "drawing" -> {
                val draw = remember { context.getSharedPreferences("draw-$device", Context.MODE_PRIVATE) }
                Choice("Draw with", listOf("Finger", "Pen"), if (draw.getBoolean("pen", false)) 1 else 0) { draw.edit().putBoolean("pen", it == 1).apply() }
                Choice("Ink on this phone", listOf("Fades", "Stays", "Hidden"), draw.getInt("ink", 0)) { draw.edit().putInt("ink", it).apply() }
                Choice("Fades after", listOf("0.5 s", "1 s", "2 s"), draw.getInt("fade_after", 1)) { draw.edit().putInt("fade_after", it).apply() }
                Choice("Fingers in pen mode", listOf("Move pointer", "Ignored"), if (draw.getBoolean("pen_fingers", true)) 0 else 1) {
                    draw.edit().putBoolean("pen_fingers", it == 0).apply()
                }
            }
            "media" -> Switch(device, "Volume keys", "media_volume_keys", true, "Change the computer's volume while Media is open")
            "share" -> Switch(device, "Sound when a file arrives", "share_sound", true)
            "clipboard" -> Switch(device, "Skip passwords and codes", "clip_skip_sensitive", true)
            "find" -> {
                var tone by remember { mutableStateOf(Opt.string(device, "find_ringtone")) }
                val pick = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
                    if (r.resultCode == Activity.RESULT_OK) {
                        @Suppress("DEPRECATION")
                        val uri = r.data?.getParcelableExtra<Uri>(RingtoneManager.EXTRA_RINGTONE_PICKED_URI)
                        tone = uri?.toString(); Opt.put(device, "find_ringtone", tone)
                    }
                }
                val name = remember(tone) {
                    tone?.let { runCatching { RingtoneManager.getRingtone(context, Uri.parse(it))?.getTitle(context) }.getOrNull() } ?: "Default"
                }
                Line("Ringtone", name) {
                    pick.launch(Intent(RingtoneManager.ACTION_RINGTONE_PICKER)
                        .putExtra(RingtoneManager.EXTRA_RINGTONE_TYPE, RingtoneManager.TYPE_RINGTONE or RingtoneManager.TYPE_ALARM)
                        .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_SILENT, false)
                        .putExtra(RingtoneManager.EXTRA_RINGTONE_EXISTING_URI, tone?.let(Uri::parse)))
                }
                Switch(device, "Flash the flashlight", "find_flash", false)
            }
        }
        HorizontalDivider(color = Line, thickness = 1.dp)
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun Heading(text: String) = Text(text, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = 1.3.sp,
    modifier = Modifier.padding(start = 20.dp, top = 24.dp, bottom = 10.dp))

@Composable
private fun Item(content: @Composable () -> Unit) {
    HorizontalDivider(color = Line, thickness = 1.dp)
    Column(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 20.dp, vertical = 12.dp), verticalArrangement = Arrangement.Center) { content() }
}

@Composable
private fun Switch(device: String, name: String, key: String, default: Boolean, detail: String? = null) {
    var on by remember { mutableStateOf(Opt.bool(device, key, default)) }
    HorizontalDivider(color = Line, thickness = 1.dp)
    androidx.compose.foundation.layout.Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable { on = !on; Opt.put(device, key, on) }.padding(horizontal = 20.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium)
            if (detail != null) Text(detail, color = Muted, fontSize = 13.sp)
        }
        Toggle(on) { on = it; Opt.put(device, key, it) }
    }
}

@Composable
private fun Line(name: String, value: String, onClick: () -> Unit) {
    HorizontalDivider(color = Line, thickness = 1.dp)
    androidx.compose.foundation.layout.Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(onClick = onClick).padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
        Text(value, color = Muted, fontSize = 15.sp)
        Spacer(Modifier.padding(4.dp))
        Glyph(Icons.CHEVRON, Muted, 16.dp)
    }
}

@Composable
private fun Choice(device: String, name: String, key: String, labels: List<String>, default: Int) {
    Choice(name, labels, Opt.int(device, key, default)) { Opt.put(device, key, it) }
}

@Composable
private fun Choice(name: String, labels: List<String>, initial: Int, onPick: (Int) -> Unit) {
    var chosen by remember { mutableIntStateOf(initial.coerceIn(0, labels.lastIndex)) }
    Item {
        Text(name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium)
        Spacer(Modifier.height(10.dp))
        androidx.compose.foundation.layout.Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            labels.forEachIndexed { i, l ->
                val on = i == chosen
                Box(Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Fg else Color.Transparent)
                    .clickable { chosen = i; onPick(i) }, contentAlignment = Alignment.Center) {
                    Text(l, color = if (on) Bg else Muted, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}
