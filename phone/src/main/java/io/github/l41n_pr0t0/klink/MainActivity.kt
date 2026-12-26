package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloat
import androidx.compose.foundation.Image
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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.ui.semantics.selected
import androidx.compose.material3.TextButton
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.pow

/** Pairing on screen: [incoming] waits for Accept or Reject here; otherwise the other side accepts. */
private data class Pairing(val id: String, val key: String, val name: String, val incoming: Boolean)

class MainActivity : AppCompatActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Look.load(this)
        DeviceLook.load(this)
        Groups.load(this)
        startForegroundService(Intent(this, KlinkService::class.java))
        val intro = savedInstanceState == null
        setContent {
            var ask by remember { mutableStateOf(Languages.unasked(this)) }
            Themed {
                if (ask) FirstLanguage { Languages.asked(this@MainActivity); ask = false } else App()
                if (intro) Intro()
            }
        }
    }

    override fun onStart() { super.onStart(); started++ }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) Clips.autoSync(this)
    }

    override fun onStop() { started--; super.onStop() }

    companion object {
        @Volatile private var started = 0
        /** Knit shows a pairing request itself then. */
        val onScreen get() = started > 0
    }
}

@Composable
private fun App() {
    var devices by remember { mutableStateOf(emptyList<Device>()) }
    var pairing by remember { mutableStateOf(PairNotice.waiting?.let { Pairing(it.id, it.key, it.name, incoming = true) }) }
    // "device:<id>", "send:<id>", "clips:<id>", "files:<id>", "sync:<id>", "settings[/page]" or null for home.
    var screen by rememberSaveable { mutableStateOf<String?>(null) }
    // The group open on home; null shows every device.
    var group by rememberSaveable { mutableStateOf<String?>(null) }
    var coreError by remember { mutableStateOf("") }
    val context = LocalContext.current

    val permissions = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {}
    LaunchedEffect(Unit) {
        // Android 17 drops every connection to the local network without ACCESS_LOCAL_NETWORK.
        permissions.launch(
            listOfNotNull(
                Manifest.permission.POST_NOTIFICATIONS.takeIf { Build.VERSION.SDK_INT >= 33 },
                "android.permission.ACCESS_LOCAL_NETWORK".takeIf { Build.VERSION.SDK_INT >= 37 },
            ).toTypedArray(),
        )
    }
    LaunchedEffect(Unit) {
        val listing = mutableListOf<Device>()
        Link.events.collect { line ->
            when (val e = parseEvent(line)) {
                is Event.DeviceLine -> listing += e.device
                Event.End -> { devices = listing.toList(); listing.clear() }
                is Event.PairRequest -> pairing = Pairing(e.id, e.key, e.name, incoming = true)
                is Event.PairRequested -> pairing = Pairing(e.id, e.key, devices.find { it.id == e.id }?.name ?: "", incoming = false)
                is Event.PairFailed -> {
                    pairing = null
                    // Cancelled here: nothing to tell.
                    if (e.code != "canceled") Toast.makeText(context, context.getString(R.string.pairing_failed, failureText(context, e.code)), Toast.LENGTH_LONG).show()
                }
                is Event.Other -> {
                    val word = line.substringBefore(' ')
                    if (word in setOf("paired", "unpaired")) pairing = null
                    if (word in setOf("link-up", "paired", "unpaired", "connected", "disconnected")) Link.send("devices")
                }
                else -> {}
            }
        }
    }
    LaunchedEffect(Unit) {
        while (true) { Link.send("devices"); delay(3000); coreError = Core.lastError() }
    }

    val p = pairing
    val s = screen
    val home = { screen = null }
    when {
        p != null -> PairScreen(p, onAccept = { Link.send("accept ${p.id}"); pairing = null },
            onReject = { Link.send("reject ${p.id}"); pairing = null })
        // "settings" from home, "settings@<device>" from a device; "/<page>" after either.
        s?.startsWith("settings") == true -> {
            val base = s.substringBefore('/')
            val from = base.substringAfter('@', "")
            SettingsScreen(s.substringAfter('/', ""), devices.find { it.id == from && it.paired },
                go = { screen = if (it == null) base else "$base/$it" },
                exit = { screen = if (from.isEmpty()) null else "device:$from" })
        }
        s?.startsWith("send:") == true -> devices.find { it.id == s.substringAfter(':') }
            ?.let { SendScreen(devices, it, onSync = { screen = "sync:${it.id}" }, onBack = { screen = "device:${it.id}" }) } ?: home()
        s?.startsWith("clips:") == true -> devices.find { it.id == s.substringAfter(':') && it.paired }?.let { d ->
            ClipsScreen(d, onPick = {
                if (d.reachable) it.send(d.id)
                val text = if (d.reachable) context.getString(R.string.sending_to, d.name) else context.getString(R.string.failure_not_reachable)
                Toast.makeText(context, text, Toast.LENGTH_SHORT).show()
            }) { screen = "device:${d.id}" }
        } ?: run { if (devices.isNotEmpty()) home() }
        s?.startsWith("files:") == true -> devices.find { it.id == s.substringAfter(':') && it.paired }
            ?.let { ComputerFilesScreen(it) { screen = "device:${it.id}" } } ?: run { if (devices.isNotEmpty()) home() }
        s?.startsWith("sync:") == true -> devices.find { it.id == s.substringAfter(':') && it.paired }
            ?.let { SyncScreen(it) { screen = "send:${it.id}" } } ?: run { if (devices.isNotEmpty()) home() }
        s?.startsWith("device:") == true -> devices.find { it.id == s.substringAfter(':') && it.paired }
            ?.let { DevicePage(it, onBack = home, onSend = { screen = "send:${it.id}" },
                onClips = { screen = "clips:${it.id}" }, onFiles = { screen = "files:${it.id}" }, onSettings = { screen = "settings@${it.id}" }) }
            ?: run { if (devices.isNotEmpty()) home() }
        else -> HomeScreen(devices, group, { group = it }, coreError, onOpen = { screen = "device:${it.id}" }, onSettings = { screen = "settings" })
    }
}

// ---- home --------------------------------------------------------------------------------------

@Composable
internal fun Label(text: String) =
    Text(text, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = spacing(1.5.sp),
        modifier = Modifier.padding(start = 20.dp, top = 24.dp, bottom = 10.dp))

@Composable
private fun HomeScreen(devices: List<Device>, open: String?, onGroup: (String?) -> Unit, coreError: String, onOpen: (Device) -> Unit, onSettings: () -> Unit) {
    val context = LocalContext.current
    val paired = devices.filter { it.paired }
    val nearby = devices.filter { !it.paired && it.reachable }
    val group = Groups.list.find { it.id == open }
    val drag = remember { DeviceDrag() }
    // Naming a new group: the device dropped on New group, or "" for an empty one.
    var naming by remember { mutableStateOf<String?>(null) }
    val snack = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()

    BackHandler(group != null) { onGroup(null) }
    // Not a function: two references to a local one count as equal, and a card would keep the one of the group open before.
    val drop: (Device, String) -> Unit = { d, target ->
        when (target) {
            NEW_GROUP -> naming = d.id
            OUT_OF_GROUP -> group?.let { Groups.put(context, it.id, d.id, false) }
            else -> Groups.put(context, target, d.id, true)
        }
    }
    fun delete(g: Group) {
        val at = Groups.list.indexOf(g)
        Groups.save(context, Groups.list - g)
        onGroup(null)
        scope.launch {
            val r = snack.showSnackbar(context.getString(R.string.deleted, g.name), context.getString(R.string.undo), duration = SnackbarDuration.Short)
            if (r == SnackbarResult.ActionPerformed) Groups.save(context, Groups.list.toMutableList().apply { add(at.coerceAtMost(size), g) })
        }
    }

    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.fillMaxWidth().height(64.dp).padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Knit", color = Fg, fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.sp, modifier = Modifier.weight(1f))
                IconButton(Icons.GEAR, stringResource(R.string.settings), onSettings)
            }
            if (paired.isNotEmpty() || Groups.list.isNotEmpty()) GroupChips(paired, group?.id, drag, onGroup, onNew = { naming = "" })
            if (group != null) GroupTitle(group) { delete(group) }
            val shown = if (group == null) paired else paired.filter { it.id in group.devices }
            // Until a device is in a group, and in every empty one.
            val hint = if (group == null) paired.isNotEmpty() && Groups.list.isNotEmpty() && Groups.list.all { g -> paired.none { it.id in g.devices } } else shown.isEmpty()
            if (hint) Text(stringResource(R.string.group_hint, stringResource(R.string.all)), color = Muted, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
            LazyColumn(Modifier.weight(1f)) {
                items(shown, key = { it.id }) { DeviceCard(it, drag, drop, onOpen) }
                if (group != null) return@LazyColumn
                if (nearby.isNotEmpty() || paired.isEmpty()) item { Label(stringResource(R.string.nearby_heading)) }
                items(nearby, key = { "n" + it.id }) { d ->
                    Row(
                        Modifier.fillMaxWidth().clickable { Link.send("pair ${d.id}") }.padding(horizontal = 20.dp, vertical = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Glyph(Icons.COMPUTER, Muted)
                        Spacer(Modifier.size(16.dp))
                        Text(d.name, color = Fg, fontSize = 17.sp, modifier = Modifier.weight(1f))
                        Text(stringResource(R.string.pair), color = Accent, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                    }
                    HorizontalDivider(color = Line, thickness = 1.dp, modifier = Modifier.padding(start = 20.dp))
                }
                if (nearby.isEmpty() && paired.isEmpty()) item { Searching() }
                if (paired.isEmpty()) item {
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable { context.startActivity(android.content.Intent(context, QrScanActivity::class.java)) }
                            .padding(horizontal = 20.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Glyph(Icons.COMPUTER, Accent)
                        Spacer(Modifier.size(16.dp))
                        Text(stringResource(R.string.scan_qr), color = Accent, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                    }
                    HorizontalDivider(color = Line, thickness = 1.dp, modifier = Modifier.padding(start = 20.dp))
                }
            }
            if (paired.none { it.reachable }) {
                Text(if (coreError.isEmpty()) stringResource(R.string.same_wifi) else stringResource(R.string.core_failed, coreError), color = Muted, fontSize = 13.sp, textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(20.dp))
            }
        }
        Dragged(drag, inGroup = group != null)
        SnackbarHost(snack, Modifier.align(Alignment.BottomCenter).padding(16.dp)) {
            Snackbar(it, containerColor = Raised, contentColor = Fg, actionColor = Accent)
        }
    }
    naming?.let { device ->
        GroupName(stringResource(R.string.new_group), onClose = { naming = null }) { Groups.add(context, it, device.ifEmpty { null }) }
    }
}

/** A paired device: icon and name on one row; ⋮ holds Icon, Colour, Groups and Unpair. Held, it can be dragged onto a group. */
@Composable
private fun DeviceCard(d: Device, drag: DeviceDrag, onDrop: (Device, String) -> Unit, onOpen: (Device) -> Unit) {
    Row(
        Modifier.padding(horizontal = 16.dp, vertical = 6.dp).fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(Surface)
            .border(1.dp, Line, RoundedCornerShape(24.dp)).clickable { onOpen(d) }.draggedDevice(d, drag, onDrop)
            .padding(start = 14.dp, top = 14.dp, bottom = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(52.dp).clip(RoundedCornerShape(16.dp)).background(Raised), contentAlignment = Alignment.Center) {
            Glyph(DeviceLook.icon(d.id), DeviceLook.color(d.id), size = 26.dp)
        }
        Spacer(Modifier.size(14.dp))
        Column(Modifier.weight(1f)) {
            Text(d.name, color = Fg, fontSize = 19.sp, fontWeight = FontWeight.Bold, maxLines = 1)
            Spacer(Modifier.height(2.dp))
            Status(d)
        }
        DeviceMenu(d)
    }
}

/** ⋮ for a paired device: Icon, Colour, Groups and Unpair. Home and the device page both show it. */
@Composable
internal fun DeviceMenu(d: Device, onUnpair: () -> Unit = {}) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    var pick by remember { mutableStateOf<String?>(null) }
    Box {
        IconButton(Icons.MORE, stringResource(R.string.more), { menu = true })
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = Raised) {
            DropdownMenuItem(text = { Text(stringResource(R.string.icon), color = Fg) }, onClick = { menu = false; pick = "icon" })
            DropdownMenuItem(text = { Text(stringResource(R.string.colour), color = Fg) }, onClick = { menu = false; pick = "colour" })
            DropdownMenuItem(text = { Text(stringResource(R.string.groups), color = Fg) }, onClick = { menu = false; pick = "groups" })
            DropdownMenuItem(text = { Text(stringResource(R.string.unpair), color = Fg) }, onClick = { menu = false; Link.send("unpair ${d.id}"); onUnpair() })
        }
    }
    if (pick == "groups") DeviceGroups(d) { pick = null }
    else if (pick != null) AlertDialog(
        onDismissRequest = { pick = null },
        containerColor = Raised,
        title = { Text(if (pick == "icon") stringResource(R.string.icon) else stringResource(R.string.colour), color = Fg) },
        text = {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (pick == "icon") for ((name, path, label) in DeviceLook.icons) {
                    val on = DeviceLook.icon(d.id) == path
                    Box(
                        Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(if (on) Accent else Surface)
                            .describe(stringResource(label)).semantics { selected = on }
                            .clickable { DeviceLook.set(context, d.id, icon = name); pick = null },
                        contentAlignment = Alignment.Center,
                    ) { Glyph(path, if (on) Bg else Fg) }
                } else for (name in listOf("") + Look.presets.map { it.first }) {
                    val on = DeviceLook.colorName(d.id) == name
                    Box(
                        Modifier.size(40.dp).border(2.dp, if (on) Fg else Color.Transparent, CircleShape).padding(4.dp).clip(CircleShape)
                            .background(if (name.isEmpty()) Fg else Look.accentColor(name))
                            .describe(if (name.isEmpty()) stringResource(R.string.plain) else Look.presetLabel(name)).semantics { selected = on }
                            .clickable { DeviceLook.set(context, d.id, color = name); pick = null },
                    )
                }
            }
        },
        confirmButton = { TextButton({ pick = null }) { Text(stringResource(R.string.close), color = Fg) } },
    )
}

/** "Connected · 82%", or "Not reachable". */
@Composable
internal fun Status(d: Device) {
    Text(
        if (d.reachable) listOfNotNull(stringResource(R.string.connected), d.battery?.let { "$it%" }).joinToString(" · ") else stringResource(R.string.not_reachable),
        color = Muted, fontSize = 14.sp,
    )
}

@Composable
private fun Searching() {
    val pulse by rememberInfiniteTransition(label = "search").animateFloat(
        0.3f, 1f, infiniteRepeatable(tween(1200), RepeatMode.Reverse), label = "pulse",
    )
    Row(Modifier.padding(horizontal = 20.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(8.dp).alpha(pulse).clip(CircleShape).background(Accent))
        Spacer(Modifier.size(12.dp))
        Text(stringResource(R.string.searching), color = Muted, fontSize = 15.sp)
    }
}

// ---- pairing: the "Big key" ------------------------------------------------------------------

@Composable
private fun PairScreen(p: Pairing, onAccept: () -> Unit, onReject: () -> Unit) {
    BackHandler(onBack = onReject)
    Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.height(24.dp))
        Text(p.name, color = Muted, fontSize = 17.sp, fontWeight = FontWeight.Medium)
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            Text(
                p.key.chunked(3).joinToString("\n"), color = Fg, fontFamily = FontFamily.Monospace, fontSize = 104.sp,
                fontWeight = FontWeight.Bold, lineHeight = 112.sp, letterSpacing = 4.sp, textAlign = TextAlign.Center,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(56.dp), verticalAlignment = Alignment.CenterVertically) {
            Round(Icons.CLOSE, if (p.incoming) stringResource(R.string.reject) else stringResource(R.string.cancel), Surface, Fg, onReject)
            if (p.incoming) Round(Icons.CHECK, stringResource(R.string.accept), Accent, Color.Black, onAccept) else Waiting()
        }
        Spacer(Modifier.height(32.dp))
    }
}

@Composable
private fun Round(path: String, label: String, fill: Color, ink: Color, onClick: () -> Unit) {
    Box(
        Modifier.size(80.dp).clip(CircleShape).background(fill).border(1.dp, Line, CircleShape)
            .clickable(onClickLabel = label, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Glyph(path, ink, 30.dp) }
}

/** The other side has to accept: a ring pulses where Accept would be. */
@Composable
private fun Waiting() {
    val t by rememberInfiniteTransition(label = "wait").animateFloat(
        0f, 1f, infiniteRepeatable(tween(1600, easing = LinearEasing)), label = "ring",
    )
    Box(Modifier.size(80.dp), contentAlignment = Alignment.Center) {
        Box(Modifier.size(80.dp).scale(0.6f + 0.6f * t).alpha(1 - t).border(2.dp, Accent, CircleShape))
        Box(Modifier.size(14.dp).clip(CircleShape).background(Accent))
    }
}

// ---- start-up animation (like Morphe's: a blurred glow pulls into focus) ---------------------

@Composable
private fun Intro() {
    val context = LocalContext.current
    if (Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f) return
    val t = remember { Animatable(0f) }
    LaunchedEffect(Unit) { t.animateTo(1f, tween(1100, easing = LinearEasing)) }
    if (t.value >= 1f) return
    fun part(from: Float, to: Float) = ((t.value - from) / (to - from)).coerceIn(0f, 1f)
    fun easeOut(x: Float) = 1 - (1 - x).pow(3)
    val bloom = easeOut(part(0f, 0.25f))
    val focus = easeOut(part(0.15f, 0.72f))
    val icon = Look.icon
    Box(
        Modifier.fillMaxSize().alpha(1 - part(0.86f, 1f)).background(Color.Black).clickable(enabled = false) {},
        contentAlignment = Alignment.Center,
    ) {
        Image(painterResource(icon.foreground), null, colorFilter = ColorFilter.tint(Color(icon.color)),
            modifier = Modifier.size(288.dp).scale(1.8f - 0.75f * focus).alpha(bloom * (1 - 0.7f * focus)).blur((70 - 40 * focus).dp))
        Image(painterResource(icon.foreground), null,
            modifier = Modifier.size(288.dp).scale(1.3f - 0.3f * focus).alpha(focus).blur((36 * (1 - focus)).dp))
    }
}
