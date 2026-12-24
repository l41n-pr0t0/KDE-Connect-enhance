package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.material3.HorizontalDivider
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.heightIn
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.size
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONArray

/** Features turned on or off per computer; the core drops an off feature's packets both ways. */
object Features {
    /** Key (as the core names it), label, icon. SMS and notifications are not in this build. */
    val all = listOf(
        Triple("remote-input", R.string.remote_input, "M7 3h10a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM5 14h14M12 14v7"),
        Triple("tv", R.string.tv_remote, Icons.TV),
        Triple("presentation", R.string.presentation, "M3 4h18M5 4v11h14V4M12 15v5M8 20h8"),
        Triple("drawing", R.string.drawing_tablet, "M4 20l4-1 11-11-3-3L5 16zM14 6l3 3"),
        Triple("gamepad", R.string.gamepad, "M6 8h12a4 4 0 0 1 4 4v1a3 3 0 0 1-5 2l-2-2H9l-2 2a3 3 0 0 1-5-2v-1a4 4 0 0 1 4-4zM7 10v4M5 12h4"),
        Triple("run-command", R.string.run_command, "M4 5h16v14H4zM7 9l3 3-3 3M12 15h5"),
        Triple("unlock", R.string.unlock, Icons.UNLOCKED),
        Triple("media", R.string.media, "M8 5v14l11-7z"),
        Triple("monitor", R.string.second_monitor, Icons.MONITOR),
        Triple("sound", R.string.sound, Icons.SPEAKER),
        Triple("mirror", R.string.mirror, Icons.MIRROR),
        Triple("share", R.string.share, "M12 15V3M7 8l5-5 5 5M5 13v7h14v-7"),
        Triple("files", R.string.files, "M3 6h6l2 2h10v11H3z"),
        Triple("photos", R.string.photos, Icons.MEDIA),
        Triple("computer-files", R.string.computer_files, Icons.COMPUTER),
        Triple("sync", R.string.folder_sync, Icons.SYNC),
        Triple("clipboard", R.string.clipboard, "M9 3h6v3H9zM7 4H5v17h14V4h-2"),
        Triple("calls", R.string.calls, "M5 4h4l2 5-3 2a11 11 0 0 0 5 5l2-3 5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2z"),
        Triple("contacts", R.string.contacts, "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0"),
        Triple("find", R.string.find_my_phone, "M8 3h8v18H8zM11 18h2M4 9v6M20 9v6"),
        Triple("battery", R.string.phone_status, "M3 8h15v8H3zM21 11v2M6 11h6v2H6z"),
    )

    private val offState = MutableStateFlow<Map<String, Set<String>>>(emptyMap())
    val off: StateFlow<Map<String, Set<String>>> = offState

    private val missingState = MutableStateFlow<Map<String, Set<String>>>(emptyMap())
    /** Features the computer cannot do (it never announced them): hidden on its page. */
    val missing: StateFlow<Map<String, Set<String>>> = missingState

    /** `features <device> off=[...] missing=[...]`. */
    fun onLine(line: String) {
        if (!line.startsWith("features ")) return
        val device = line.split(' ').getOrNull(1) ?: return
        fun set(key: String) = runCatching {
            JSONArray(line.substringAfter(" $key=", "[]").substringBefore(' ')).let { a -> (0 until a.length()).map(a::getString).toSet() }
        }.getOrNull()
        val list = set("off") ?: return
        offState.update { it + (device to list) }
        missingState.update { it + (device to set("missing").orEmpty()) }
    }

    fun set(device: String, key: String, on: Boolean) {
        offState.update { all -> all + (device to all[device].orEmpty().let { if (on) it - key else it + key }) }
        // While it is off nothing gets through, so the wallpaper goes first.
        if (key == "photos" && !on) Photos.forget(device)
        Link.send("feature $device $key ${if (on) "on" else "off"}")
        if (key == "photos" && on) { Photos.changed("wallpaper"); Photos.changed("photos") }
    }
}

/** A device's own settings: its Plugins, each on or off and with its settings behind the gear. */
@Composable
fun FeaturesPage(d: Device, onBack: () -> Unit) {
    var settings by rememberSaveable { mutableStateOf<String?>(null) }
    settings?.let { return FeatureSettingsPage(d.id, it) { settings = null } }
    BackHandler(onBack = onBack)
    LaunchedEffect(d.id) { Link.send("features ${d.id}") }
    val all by Features.off.collectAsState()
    val off = all[d.id].orEmpty()
    // What the computer cannot do at all is not offered.
    val missingAll by Features.missing.collectAsState()
    val shown = Features.all.filter { it.first !in missingAll[d.id].orEmpty() }
    var list by remember { mutableStateOf(Opt.app("plugins_view", 0) == 1) }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Row(Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 20.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icons.BACK, stringResource(R.string.back), onBack)
            Spacer(Modifier.weight(1f))
            IconButton(if (list) GRID else LIST, if (list) stringResource(R.string.show_as_grid) else stringResource(R.string.show_as_list), {
                list = !list; Opt.putApp("plugins_view", if (list) 1 else 0)
            })
        }
        Text(stringResource(R.string.plugins), color = Fg, fontSize = 40.sp, fontWeight = FontWeight.Bold, letterSpacing = spacing((-0.8).sp),
            modifier = Modifier.padding(start = 20.dp, top = 4.dp, bottom = 20.dp))
        if (list) {
            for ((key, name, icon) in shown) {
                val label = stringResource(name)
                val on = key !in off
                HorizontalDivider(color = Line, thickness = 1.dp)
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(enabled = key in FEATURE_PAGES) { settings = key }.padding(start = 20.dp, end = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Glyph(icon, if (on) Fg else Muted)
                    Spacer(Modifier.width(14.dp))
                    Text(label, color = if (on) Fg else Muted, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                    if (key in FEATURE_PAGES) { Glyph(Icons.CHEVRON, Muted, 16.dp); Spacer(Modifier.width(12.dp)) }
                    Box(Modifier.semantics { contentDescription = label }) { Toggle(on) { Features.set(d.id, key, it) } }
                }
            }
            HorizontalDivider(color = Line, thickness = 1.dp)
        } else Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (row in shown.chunked(3)) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((key, name, icon) in row) {
                    val label = stringResource(name)
                    val on = key !in off
                    val shape = RoundedCornerShape(14.dp)
                    Box(Modifier.weight(1f)) {
                        Column(
                            Modifier.fillMaxWidth().height(76.dp).clip(shape).background(if (on) Fg else Surface).border(1.dp, if (on) Fg else Line, shape)
                                .semantics { role = Role.Switch; selected = on }
                                .clickable { Features.set(d.id, key, !on) }.padding(start = 10.dp, top = 11.dp, end = 10.dp, bottom = 10.dp),
                            verticalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Glyph(icon, if (on) Bg else Muted)
                            Text(label, color = if (on) Bg else Muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, lineHeight = 15.sp)
                        }
                        if (key in FEATURE_PAGES) Box(
                            Modifier.align(Alignment.TopEnd).size(44.dp).clip(RoundedCornerShape(14.dp)).clickable { settings = key }
                                .describe(stringResource(R.string.feature_settings, label)),
                            contentAlignment = Alignment.Center,
                        ) { Glyph(Icons.GEAR, if (on) Bg else Muted, 17.dp) }
                    }
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

private const val GRID = "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z"
private const val LIST = "M8 6h13M8 12h13M8 18h13M3 6h0M3 12h0M3 18h0"
