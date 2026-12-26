package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.media.RingtoneManager
import android.net.Uri
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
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
    val SPEEDS = listOf(R.string.slow, R.string.normal, R.string.fast)
    fun pointerFactor(d: String) = listOf(1.0f, 1.6f, 2.4f)[int(d, "touch_speed", 1).coerceIn(0, 2)]
    fun scrollDivisor(d: String) = listOf(12f, 8f, 5f)[int(d, "scroll_speed", 1).coerceIn(0, 2)]
    fun laserFactor(d: String) = listOf(0.6f, 1f, 1.6f)[int(d, "laser_speed", 1).coerceIn(0, 2)]
}

/** Features with a settings page, in the Plugins grid's order. */
val FEATURE_PAGES = setOf("remote-input", "presentation", "drawing", "unlock", "media", "share", "photos", "clipboard", "find")

/** What a plugin does and how to use it, where that is not plain from its name: (what, how). */
private val ABOUT = mapOf(
    "remote-input" to (R.string.about_remote_input to R.string.how_remote_input),
    "presentation" to (R.string.about_presentation to R.string.how_presentation),
    "drawing" to (R.string.about_drawing to R.string.how_drawing),
    "clipboard" to (R.string.about_clipboard to R.string.how_clipboard),
    "photos" to (R.string.about_photos to R.string.how_photos),
    "find" to (R.string.about_find to R.string.how_find),
)

@Composable
fun FeatureSettingsPage(device: String, key: String, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val title = stringResource(Features.all.firstOrNull { it.first == key }?.second ?: return onBack())
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Box(Modifier.padding(start = 8.dp, top = 20.dp, bottom = 8.dp)) { IconButton(Icons.BACK, stringResource(R.string.back), onBack) }
        Text(title, color = Fg, fontSize = 40.sp, fontWeight = FontWeight.Bold, letterSpacing = spacing((-0.8).sp),
            modifier = Modifier.padding(start = 20.dp, top = 4.dp, bottom = 12.dp))
        ABOUT[key]?.let { (what, how) ->
            Text(stringResource(what), color = Fg, fontSize = 16.sp, lineHeight = 22.sp, modifier = Modifier.padding(horizontal = 20.dp))
            Text(stringResource(how), color = Muted, fontSize = 14.sp, lineHeight = 20.sp, modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 16.dp))
        }
        when (key) {
            "remote-input" -> {
                Heading(stringResource(R.string.touchpad_heading))
                Choice(device, stringResource(R.string.speed), "touch_speed", Opt.SPEEDS.map { stringResource(it) }, 1)
                Switch(device, stringResource(R.string.reverse_scrolling), "scroll_reverse", false)
                Choice(device, stringResource(R.string.scroll_speed), "scroll_speed", Opt.SPEEDS.map { stringResource(it) }, 1)
                Switch(device, stringResource(R.string.mouse_buttons), "mouse_buttons", true)
                Switch(device, stringResource(R.string.drag_and_drop), "drag", true, stringResource(R.string.drag_detail))
            }
            "presentation" -> {
                Switch(device, stringResource(R.string.volume_changes_slides), "present_volume_keys", true)
                Choice(device, stringResource(R.string.pointer_speed), "laser_speed", Opt.SPEEDS.map { stringResource(it) }, 1)
            }
            "drawing" -> {
                val draw = remember { context.getSharedPreferences("draw-$device", Context.MODE_PRIVATE) }
                Choice(stringResource(R.string.draw_with), listOf(stringResource(R.string.finger), stringResource(R.string.pen)), if (draw.getBoolean("pen", false)) 1 else 0) { draw.edit().putBoolean("pen", it == 1).apply() }
                Choice(stringResource(R.string.ink_on_phone), INK.map { stringResource(it) }, draw.getInt("ink", 0)) { draw.edit().putInt("ink", it).apply() }
                Choice(stringResource(R.string.fades_after), FADE_MS.map { stringResource(it.second) }, draw.getInt("fade_after", 1)) { draw.edit().putInt("fade_after", it).apply() }
                Choice(stringResource(R.string.fingers_in_pen_mode), listOf(stringResource(R.string.move_pointer), stringResource(R.string.ignored)), if (draw.getBoolean("pen_fingers", true)) 0 else 1) {
                    draw.edit().putBoolean("pen_fingers", it == 0).apply()
                }
            }
            "unlock" -> {
                Choice(stringResource(R.string.unlock_next), listOf(stringResource(R.string.unlock_type), stringResource(R.string.unlock_biometric)),
                    Unlock.how(device).coerceAtLeast(Unlock.TYPE)) { Unlock.setHow(context, device, it) }
                Text(stringResource(R.string.unlock_biometric_detail), color = Muted, fontSize = 14.sp, lineHeight = 20.sp,
                    modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 16.dp))
            }
            "media" -> Switch(device, stringResource(R.string.volume_keys), "media_volume_keys", true, stringResource(R.string.volume_keys_detail))
            "share" -> Switch(device, stringResource(R.string.sound_on_file), "share_sound", true)
            "photos" -> {
                var which by remember { mutableIntStateOf(Opt.int(device, "wallpaper", Photos.OWN)) }
                var again by remember { mutableIntStateOf(0) }
                fun use(w: Int) { which = w; Opt.put(device, "wallpaper", w); Photos.changed("wallpaper") }
                val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
                    if (uri == null) again++ else Thread {
                        val ok = Photos.pick(context, device, uri)
                        (context as Activity).runOnUiThread {
                            if (ok) use(Photos.PICKED) else { again++; Toast.makeText(context, context.getString(R.string.failure_unreadable), Toast.LENGTH_SHORT).show() }
                        }
                    }.start()
                }
                // Redraws the choice, which has moved to the picture, when none was picked in the end.
                key(which, again) {
                    Choice(stringResource(R.string.wallpaper), listOf(R.string.wallpaper_own, R.string.wallpaper_picked, R.string.off).map { stringResource(it) }, which) {
                        if (it != Photos.PICKED) use(it) else pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                    }
                }
            }
            "clipboard" -> {
                LaunchedEffect(device) { Link.send("clip-prefs $device") }
                val prefsMap by Clips.prefs.collectAsState()
                val myName by Clips.myName.collectAsState()
                val peerName = Send.paired.find { it.id == device }?.name?.ifBlank { device } ?: device
                val pref = prefsMap[device] ?: ClipPrefs()
                val modes = listOf("auto", "manual")
                key(pref.mode) {
                    Choice(
                        stringResource(R.string.clip_sync_mode),
                        listOf(stringResource(R.string.clip_mode_auto), stringResource(R.string.clip_mode_manual)),
                        modes.indexOf(pref.mode).coerceAtLeast(0),
                    ) { Clips.setPrefs(device, modes[it], pref.direction) }
                }
                Heading(stringResource(R.string.clip_sync_direction))
                val dirs = listOf(
                    "both" to stringResource(R.string.clip_dir_both),
                    "send" to stringResource(R.string.clip_dir_from_to, myName, peerName),
                    "receive" to stringResource(R.string.clip_dir_from_to, peerName, myName),
                )
                dirs.forEach { (dirKey, label) ->
                    val on = pref.direction == dirKey
                    HorizontalDivider(color = Line, thickness = 1.dp)
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable { Clips.setPrefs(device, pref.mode, dirKey) }
                            .padding(horizontal = 20.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(label, color = if (on) Fg else Muted, fontSize = 16.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium, modifier = Modifier.weight(1f))
                        if (on) Glyph(Icons.CHECK, Accent, 20.dp)
                    }
                }
                Switch(device, stringResource(R.string.skip_sensitive), "clip_skip_sensitive", true)
                Text(stringResource(R.string.clip_tile_hint), color = Muted, fontSize = 13.sp, lineHeight = 19.sp,
                    modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 16.dp))
            }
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
                    tone?.let { runCatching { RingtoneManager.getRingtone(context, Uri.parse(it))?.getTitle(context) }.getOrNull() } ?: context.getString(R.string.default_ringtone)
                }
                Line(stringResource(R.string.ringtone), name) {
                    pick.launch(Intent(RingtoneManager.ACTION_RINGTONE_PICKER)
                        .putExtra(RingtoneManager.EXTRA_RINGTONE_TYPE, RingtoneManager.TYPE_RINGTONE or RingtoneManager.TYPE_ALARM)
                        .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_SILENT, false)
                        .putExtra(RingtoneManager.EXTRA_RINGTONE_EXISTING_URI, tone?.let(Uri::parse)))
                }
                Switch(device, stringResource(R.string.flash_flashlight), "find_flash", false)
            }
        }
        HorizontalDivider(color = Line, thickness = 1.dp)
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun Heading(text: String) = Text(text, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = spacing(1.3.sp),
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
