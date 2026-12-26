package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Process
import android.provider.Settings as AndroidSettings
import androidx.activity.compose.BackHandler
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.rememberLauncherForActivityResult
import android.widget.Toast
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import androidx.compose.ui.draw.alpha
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.key
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.ExperimentalFoundationApi
import org.json.JSONObject

private const val REPO = "https://github.com/l41n-pr0t0/Knit"

/**
 * Settings and its pages ("", "language", "name", "ip", "about", "plugins"): one screen from home and from a
 * device. Opened from a device ([device]), its Plugins are open; from home they are greyed.
 * [go] moves between pages (null for the main one); [exit] goes back where Settings came from.
 */
@Composable
fun SettingsScreen(page: String, device: Device?, go: (String?) -> Unit, exit: () -> Unit) {
    val back = { if (page.isEmpty()) exit() else go(null) }
    BackHandler(onBack = back)
    when (page) {
        "name" -> NamePage(back)
        "ip" -> AddressPage(back)
        "language" -> Page(stringResource(R.string.language), back) { LanguageRows() }
        "about" -> AboutPage(back)
        "plugins" -> device?.let { FeaturesPage(it, back) } ?: back()
        else -> MainSettings(back, device, open = { go(it) })
    }
}

/** This app's log, shared as a text file (for bug reports). */
private fun exportLogs(context: Context) {
    val file = File(context.cacheDir, "outgoing/knit-log.txt").apply { parentFile?.mkdirs() }
    runCatching {
        val p = ProcessBuilder("logcat", "-d", "-v", "time", "--pid=${android.os.Process.myPid()}").redirectErrorStream(true).start()
        file.writeBytes(p.inputStream.readBytes())
    }
    val uri = androidx.core.content.FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_STREAM, uri)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), context.getString(R.string.export_logs)))
}

@Composable
private fun Page(title: String, onBack: () -> Unit, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Row(Modifier.padding(start = 8.dp, top = 8.dp)) { IconButton(Icons.BACK, stringResource(R.string.back), onBack) }
        Text(title, color = Fg, fontSize = 40.sp, fontWeight = FontWeight.Bold, letterSpacing = spacing((-0.8).sp), lineHeight = 42.sp,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 12.dp))
        content()
        Spacer(Modifier.height(32.dp))
    }
}

@Composable
private fun Section(text: String) = Text(text, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = spacing(1.3.sp),
    modifier = Modifier.padding(start = 20.dp, top = 28.dp, bottom = 10.dp))

/** A flat row: name on the left, value on the right. */
@Composable
private fun SettingRow(name: String, value: String? = null, mono: Boolean = false, enabled: Boolean = true, onClick: (() -> Unit)?) {
    HorizontalDivider(color = Line, thickness = 1.dp)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).alpha(if (enabled) 1f else 0.38f)
            .let { if (onClick != null && enabled) it.clickable(onClick = onClick) else it }.padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
        value?.let { Text(it, color = Muted, fontSize = if (mono) 13.sp else 15.sp, fontFamily = if (mono) FontFamily.Monospace else null) }
        if (onClick != null) { Spacer(Modifier.size(8.dp)); Glyph(Icons.CHEVRON, Muted.copy(alpha = 0.6f), 16.dp) }
    }
}

/** Asks GitHub for a newer Knit when tapped, and only then. With one found, a tap installs it. */
@Composable
private fun UpdateRow() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var state by remember { mutableStateOf<Int?>(null) }
    var found by remember { mutableStateOf<Update?>(null) }
    var percent by remember { mutableStateOf<Int?>(null) }
    fun install(update: Update) {
        if (percent != null) return
        percent = 0
        scope.launch {
            val app = context.applicationContext
            val result = withContext(Dispatchers.IO) { runCatching { Updates.install(app, update) { percent = it } } }
            percent = null
            if (result.isFailure) Toast.makeText(context, context.getString(R.string.update_not_installed), Toast.LENGTH_LONG).show()
        }
    }
    val allow = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (context.packageManager.canRequestPackageInstalls()) found?.let(::install)
    }
    val value = percent?.let { stringResource(R.string.update_downloading, it) }
        ?: found?.let { stringResource(R.string.update_found, it.version) } ?: state?.let { stringResource(it) }
    SettingRow(stringResource(R.string.check_updates), value) {
        val update = found
        if (update != null) {
            if (update.apk == null) context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(update.page)))
            else if (context.packageManager.canRequestPackageInstalls()) install(update)
            else allow.launch(Intent(AndroidSettings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}")))
        } else if (state != R.string.update_checking) {
            state = R.string.update_checking
            scope.launch {
                val result = withContext(Dispatchers.IO) { runCatching { Updates.check(Updates.installed(context)) } }
                found = result.getOrNull()
                state = if (result.isSuccess) R.string.update_none else R.string.update_failed
            }
        }
    }
}

/** Where files from computers go. */
@Composable
private fun ReceivedRows() {
    val context = LocalContext.current
    var folder by remember { mutableStateOf(Received.folder()) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) { Received.choose(context, tree); folder = tree }
    }
    // The end of a long path says more than its start.
    val name = folder?.let(Received::name)?.let { if (it.length > 24) "…" + it.takeLast(23) else it } ?: Received.USUAL
    SettingRow(stringResource(R.string.received_files), name) { pick.launch(null) }
    if (folder != null) SettingRow(stringResource(R.string.use_folder, Received.USUAL)) { Received.choose(context, null); folder = null }
}

@Composable
private fun MainSettings(onBack: () -> Unit, device: Device?, open: (String) -> Unit) {
    val context = LocalContext.current
    var confirm by remember { mutableStateOf<AppIcon?>(null) }
    var picker by remember { mutableStateOf(false) }
    Page(stringResource(R.string.settings), onBack) {
        Section(stringResource(R.string.appearance_heading))
        HorizontalDivider(color = Line, thickness = 1.dp)
        Column(Modifier.padding(horizontal = 20.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(stringResource(R.string.theme), color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium)
            Row(Modifier.fillMaxWidth().border(1.dp, Line, RoundedCornerShape(14.dp)).padding(4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (t in Look.Theme.entries) {
                    val on = Look.theme == t
                    Box(
                        Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Fg else Color.Transparent)
                            .semantics { selected = on }.clickable { Look.theme = t; Look.save(context) },
                        contentAlignment = Alignment.Center,
                    ) { Text(stringResource(t.label), color = if (on) Bg else Muted, fontSize = 14.sp, fontWeight = FontWeight.SemiBold) }
                }
            }
        }
        HorizontalDivider(color = Line, thickness = 1.dp)
        Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row {
                Text(stringResource(R.string.app_icon), color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                Text(stringResource(Look.icon.label), color = Muted, fontSize = 14.sp)
            }
            for (row in AppIcon.entries.chunked(5)) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                for (i in row) {
                    val on = Look.icon == i
                    Box(
                        Modifier.weight(1f).aspectRatio(1f).border(2.dp, if (on) Accent else Color.Transparent, RoundedCornerShape(16.dp)).padding(4.dp)
                            .clip(RoundedCornerShape(12.dp)).background(Color.Black).border(1.dp, Line, RoundedCornerShape(12.dp))
                            .describe(stringResource(i.label)).semantics { selected = on }.clickable { if (!on) confirm = i },
                    ) { Image(painterResource(i.foreground), null, Modifier.fillMaxSize()) }
                }
                repeat(5 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        HorizontalDivider(color = Line, thickness = 1.dp)
        Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row {
                Text(stringResource(R.string.accent_colour), color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                Text(if (Look.accent.startsWith("#")) Look.accent.uppercase() else Look.presetLabel(Look.accent), color = Muted, fontSize = 14.sp)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                for ((name, light, _) in Look.presets) Swatch(Brush.linearGradient(listOf(Color(light), Look.accentColor(name, onDark = false))), Look.presetLabel(name), Look.accent == name) {
                    Look.accent = name; Look.save(context)
                }
                Swatch(Brush.sweepGradient(listOf(Color.Red, Color.Yellow, Color.Green, Color.Cyan, Color.Blue, Color.Magenta, Color.Red)),
                    stringResource(R.string.any_colour), Look.accent.startsWith("#")) { picker = true }
            }
        }

        Section(stringResource(R.string.this_phone_heading))
        SettingRow(stringResource(R.string.language), Languages.chosen()?.let(Languages::name) ?: stringResource(R.string.system_default)) { open("language") }
        SettingRow(stringResource(R.string.name), phoneName(context)) { open("name") }
        ReceivedRows()

        Section(stringResource(R.string.connections_heading))
        SettingRow(stringResource(R.string.scan_qr)) {
            context.startActivity(android.content.Intent(context, QrScanActivity::class.java))
        }
        SettingRow(stringResource(R.string.add_by_ip)) { open("ip") }
        RelayRow()

        Section(stringResource(R.string.plugins_heading))
        val offAll by Features.off.collectAsState()
        val missingAll by Features.missing.collectAsState()
        val on = device?.let { d -> Features.all.count { it.first !in offAll[d.id].orEmpty() && it.first !in missingAll[d.id].orEmpty() } }
        // Plugins belong to one computer: open a device for them.
        SettingRow(stringResource(R.string.plugins), on?.let { stringResource(R.string.plugins_on, it) }, enabled = device != null) { open("plugins") }

        Section(stringResource(R.string.help_heading))
        SettingRow(stringResource(R.string.export_logs)) { exportLogs(context) }
        UpdateRow()
        SettingRow(stringResource(R.string.about), remember { Updates.installed(context) }, mono = true) { open("about") }
        HorizontalDivider(color = Line, thickness = 1.dp)
    }

    confirm?.let { icon ->
        AlertDialog(
            onDismissRequest = { confirm = null },
            containerColor = Raised,
            title = { Text(stringResource(R.string.use_icon, stringResource(icon.label)), color = Fg) },
            text = { Text(stringResource(R.string.icon_restart), color = Muted) },
            confirmButton = { TextButton({ confirm = null; icon.select(context) }) { Text(stringResource(R.string.close_now), color = Accent) } },
            dismissButton = { TextButton({ confirm = null }) { Text(stringResource(R.string.cancel), color = Fg) } },
        )
    }
    if (picker) AccentPicker(onDone = { picker = false })
}

@Composable
private fun RelayRow() {
    var relay by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        Link.send("relay-status")
        Link.events.collect { line ->
            if (line.startsWith("relay-state ")) {
                val addr = line.removePrefix("relay-state ").trim()
                relay = addr.takeIf { it.isNotEmpty() && it != "none" }
            }
        }
    }
    SettingRow(
        stringResource(R.string.relay_label),
        relay ?: stringResource(R.string.relay_none),
        enabled = relay != null,
        mono = relay != null,
    ) { confirm = true }
    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            containerColor = Raised,
            title = { Text(stringResource(R.string.relay_clear), color = Fg) },
            text = { Text(relay.orEmpty(), color = Muted) },
            confirmButton = {
                TextButton({
                    confirm = false
                    Link.send("relay-clear")
                }) { Text(stringResource(R.string.delete), color = Accent) }
            },
            dismissButton = {
                TextButton({ confirm = false }) { Text(stringResource(R.string.cancel), color = Fg) }
            },
        )
    }
}

@Composable
private fun Swatch(fill: Brush, label: String, on: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.size(40.dp).border(2.dp, if (on) Fg else Color.Transparent, CircleShape).padding(4.dp).clip(CircleShape).background(fill)
            .semantics { contentDescription = label; selected = on }.clickable(onClick = onClick),
    )
}

/** Any colour: hue, saturation and brightness, or a hex code. */
@Composable
private fun AccentPicker(onDone: () -> Unit) {
    val context = LocalContext.current
    val start = FloatArray(3).also { android.graphics.Color.colorToHSV(Look.accentColor().toArgb(), it) }
    var h by remember { mutableFloatStateOf(start[0]) }
    var s by remember { mutableFloatStateOf(start[1]) }
    var v by remember { mutableFloatStateOf(start[2]) }
    val color = Color(android.graphics.Color.HSVToColor(floatArrayOf(h, s, v)))
    var hex by remember { mutableStateOf(String.format("#%06X", color.toArgb() and 0xFFFFFF)) }
    fun fromSliders() { hex = String.format("#%06X", Color(android.graphics.Color.HSVToColor(floatArrayOf(h, s, v))).toArgb() and 0xFFFFFF) }
    val sliderColors = SliderDefaults.colors(thumbColor = Fg, activeTrackColor = color, inactiveTrackColor = Line)
    AlertDialog(
        onDismissRequest = onDone,
        containerColor = Raised,
        title = { Text(stringResource(R.string.accent_colour), color = Fg) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(14.dp)).background(color))
                Text(stringResource(R.string.hue), color = Muted, fontSize = 13.sp, modifier = Modifier.padding(top = 8.dp))
                Slider(h, { h = it; fromSliders() }, valueRange = 0f..360f, colors = sliderColors)
                Text(stringResource(R.string.saturation), color = Muted, fontSize = 13.sp)
                Slider(s, { s = it; fromSliders() }, colors = sliderColors)
                Text(stringResource(R.string.brightness), color = Muted, fontSize = 13.sp)
                Slider(v, { v = it; fromSliders() }, colors = sliderColors)
                BasicTextField(
                    hex,
                    { t ->
                        hex = t
                        runCatching { android.graphics.Color.parseColor(t.trim()) }.getOrNull()?.let { c ->
                            val hsv = FloatArray(3).also { android.graphics.Color.colorToHSV(c, it) }
                            h = hsv[0]; s = hsv[1]; v = hsv[2]
                        }
                    },
                    textStyle = TextStyle(color = Fg, fontSize = 16.sp, fontFamily = FontFamily.Monospace),
                    cursorBrush = SolidColor(Accent), singleLine = true,
                    modifier = Modifier.fillMaxWidth().border(1.dp, Line, RoundedCornerShape(12.dp)).padding(14.dp).describe(stringResource(R.string.hex_colour)),
                )
            }
        },
        confirmButton = {
            TextButton({ Look.accent = String.format("#%06X", color.toArgb() and 0xFFFFFF); Look.save(context); onDone() }) { Text(stringResource(R.string.use), color = Accent) }
        },
        dismissButton = { TextButton(onDone) { Text(stringResource(R.string.cancel), color = Fg) } },
    )
}

// ---- this phone's name -------------------------------------------------------------------------

private fun deviceFile(context: Context) = File(File(context.filesDir, "klink"), "device.json")

fun phoneName(context: Context): String =
    runCatching { JSONObject(deviceFile(context).readText()).optString("device_name") }.getOrNull()?.ifBlank { null } ?: Build.MODEL

/** The protocol's rules for a name: no quotes or punctuation it reserves, at most 32 characters. */
private fun cleanName(s: String) = s.filterNot { it in "\"',;:.!?()[]<>" }.trim().take(32)

@Composable
private fun NamePage(onBack: () -> Unit) {
    val context = LocalContext.current
    var name by remember { mutableStateOf(phoneName(context)) }
    Page(stringResource(R.string.name), onBack) {
        Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Field(name, { name = it }, stringResource(R.string.shown_on_computer))
            Primary(stringResource(R.string.save), Modifier.fillMaxWidth()) {
                val clean = cleanName(name)
                if (clean.isEmpty() || clean == phoneName(context)) return@Primary onBack()
                val f = deviceFile(context)
                val json = runCatching { JSONObject(f.readText()) }.getOrDefault(JSONObject())
                f.writeText(json.put("device_name", clean).toString())
                restart(context)
            }
        }
    }
}

/** The core reads the name when it starts, and it starts once per process: start the app again. */
private fun restart(context: Context) {
    val activity = context as Activity
    context.stopService(Intent(context, KlinkService::class.java))
    activity.startActivity(Intent.makeRestartActivityTask(activity.componentName))
    Process.killProcess(Process.myPid())
}

@Composable
internal fun Field(value: String, onChange: (String) -> Unit, hint: String, keyboard: KeyboardOptions = KeyboardOptions.Default) {
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(16.dp)) {
        if (value.isEmpty()) Text(hint, color = Muted, fontSize = 16.sp)
        BasicTextField(value, onChange, textStyle = TextStyle(color = Fg, fontSize = 16.sp), cursorBrush = SolidColor(Accent),
            singleLine = true, keyboardOptions = keyboard, modifier = Modifier.fillMaxWidth().semantics { contentDescription = hint })
    }
    if (value.isNotEmpty()) Text(hint, color = Muted, fontSize = 13.sp, modifier = Modifier.padding(start = 4.dp))
}

// ---- add a device by its address ---------------------------------------------------------------

object Addresses {
    fun saved(context: Context): Set<String> = Look.prefs(context).getStringSet("addresses", emptySet())!!.toSet()
    fun save(context: Context, all: Set<String>) = Look.prefs(context).edit().putStringSet("addresses", all).apply()

    /** Saved addresses are tried again whenever the core starts. */
    fun connectAll(context: Context) = saved(context).forEach { Link.send("connect $it") }
}

@Composable
private fun AddressPage(onBack: () -> Unit) {
    val context = LocalContext.current
    var host by remember { mutableStateOf("") }
    var saved by remember { mutableStateOf(Addresses.saved(context)) }
    fun add() {
        if (host.isEmpty()) return
        Link.send("connect $host")
        saved = saved + host; Addresses.save(context, saved); host = ""
    }
    val snack = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) {
        Link.events.collect { line ->
            (parseEvent(line) as? Event.ConnectFailed)?.let { snack.showSnackbar(context.getString(R.string.connect_failed, it.address)) }
        }
    }
    // Deleted, with Undo for a few seconds.
    fun remove(a: String) {
        saved = saved - a; Addresses.save(context, saved)
        scope.launch {
            snack.currentSnackbarData?.dismiss()
            if (snack.showSnackbar(context.getString(R.string.deleted, a), context.getString(R.string.undo), duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) {
                saved = saved + a; Addresses.save(context, saved); Link.send("connect $a")
            }
        }
    }
    Box(Modifier.fillMaxSize()) {
    Page(stringResource(R.string.add_by_ip), onBack) {
        // One slim field; the arrow (or the keyboard's Go) adds it.
        Row(
            Modifier.padding(horizontal = 20.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp))
                .padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f).padding(vertical = 16.dp)) {
                if (host.isEmpty()) Text(stringResource(R.string.ip_hint), color = Muted, fontSize = 16.sp)
                BasicTextField(host, { host = it.trim() }, textStyle = TextStyle(color = Fg, fontSize = 16.sp), cursorBrush = SolidColor(Accent),
                    singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = { add() }),
                    modifier = Modifier.fillMaxWidth().describe(stringResource(R.string.ip_hint)))
            }
            if (host.isNotEmpty()) IconButton(Icons.UP_ARROW, stringResource(R.string.add), { add() }, Accent)
        }
        if (saved.isNotEmpty()) {
            Section(stringResource(R.string.saved_heading))
            for (a in saved.sorted()) key(a) { SavedAddress(a) { remove(a) } }
            HorizontalDivider(color = Line, thickness = 1.dp)
        }
    }
    SnackbarHost(snack, Modifier.align(Alignment.BottomCenter).padding(16.dp)) {
        Snackbar(it, containerColor = Raised, contentColor = Fg, actionColor = Accent)
    }
    }
}

/** Swipe either way to delete, as in Gmail; or hold for Android's menu with Delete. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SavedAddress(address: String, onDelete: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val swipe = rememberSwipeToDismissBoxState(confirmValueChange = { if (it != SwipeToDismissBoxValue.Settled) onDelete(); true })
    HorizontalDivider(color = Line, thickness = 1.dp)
    SwipeToDismissBox(
        swipe,
        backgroundContent = {
            Box(Modifier.fillMaxSize().background(Color(0xFFB3261E)).padding(horizontal = 20.dp),
                contentAlignment = if (swipe.dismissDirection == SwipeToDismissBoxValue.EndToStart) Alignment.CenterEnd else Alignment.CenterStart) {
                Text(stringResource(R.string.delete), color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
        },
    ) {
        Row(
            Modifier.fillMaxWidth().height(56.dp).background(Bg).combinedClickable(onClick = {}, onLongClick = { menu = true })
                .padding(start = 20.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(address, color = Fg, fontSize = 15.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.weight(1f))
            Box {
                DropdownMenu(menu, { menu = false }, containerColor = Raised) {
                    DropdownMenuItem({ Text(stringResource(R.string.delete), color = Fg) }, { menu = false; onDelete() })
                }
            }
        }
    }
}

// ---- about -------------------------------------------------------------------------------------

@Composable
private fun AboutPage(onBack: () -> Unit) {
    val context = LocalContext.current
    fun open(url: String) = context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    Page(stringResource(R.string.about), onBack) {
        Column(Modifier.fillMaxWidth().padding(vertical = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.size(96.dp).clip(RoundedCornerShape(24.dp)).background(Color.Black).border(1.dp, Line, RoundedCornerShape(24.dp))) {
                Image(painterResource(Look.icon.foreground), null, Modifier.fillMaxSize())
            }
            Spacer(Modifier.height(16.dp))
            Text("Knit", color = Fg, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.sp)
            Text(remember { Updates.installed(context) }, color = Muted, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
        }
        Section(stringResource(R.string.credits_heading))
        SettingRow("Harshul Kala", stringResource(R.string.maintainer), onClick = null)
        SettingRow("Navya TS", stringResource(R.string.app_logo), onClick = null)
        Section(stringResource(R.string.project_heading))
        SettingRow(stringResource(R.string.source_code)) { open(REPO) }
        SettingRow(stringResource(R.string.report_bug)) { open("$REPO/issues") }
        HorizontalDivider(color = Line, thickness = 1.dp)
    }
}
