package io.github.l41n_pr0t0.klink

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Process
import androidx.activity.compose.BackHandler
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
import kotlinx.coroutines.launch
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
 * Settings and its pages ("", "name", "ip", "about", "plugins"): one screen from home and from a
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
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), "Export logs"))
}

@Composable
private fun Page(title: String, onBack: () -> Unit, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Row(Modifier.padding(start = 8.dp, top = 8.dp)) { IconButton(Icons.BACK, "Back", onBack) }
        Text(title, color = Fg, fontSize = 40.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.8).sp, lineHeight = 42.sp,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 12.dp))
        content()
        Spacer(Modifier.height(32.dp))
    }
}

@Composable
private fun Section(text: String) = Text(text, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = 1.3.sp,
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

@Composable
private fun MainSettings(onBack: () -> Unit, device: Device?, open: (String) -> Unit) {
    val context = LocalContext.current
    var confirm by remember { mutableStateOf<AppIcon?>(null) }
    var picker by remember { mutableStateOf(false) }
    Page("Settings", onBack) {
        Section("APPEARANCE")
        HorizontalDivider(color = Line, thickness = 1.dp)
        Column(Modifier.padding(horizontal = 20.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Theme", color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium)
            Row(Modifier.fillMaxWidth().border(1.dp, Line, RoundedCornerShape(14.dp)).padding(4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (t in Look.Theme.entries) {
                    val on = Look.theme == t
                    Box(
                        Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Fg else Color.Transparent)
                            .semantics { selected = on }.clickable { Look.theme = t; Look.save(context) },
                        contentAlignment = Alignment.Center,
                    ) { Text(t.name, color = if (on) Bg else Muted, fontSize = 14.sp, fontWeight = FontWeight.SemiBold) }
                }
            }
        }
        HorizontalDivider(color = Line, thickness = 1.dp)
        Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row {
                Text("App icon", color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                Text(Look.icon.label, color = Muted, fontSize = 14.sp)
            }
            for (row in AppIcon.entries.chunked(5)) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                for (i in row) {
                    val on = Look.icon == i
                    Box(
                        Modifier.weight(1f).aspectRatio(1f).border(2.dp, if (on) Accent else Color.Transparent, RoundedCornerShape(16.dp)).padding(4.dp)
                            .clip(RoundedCornerShape(12.dp)).background(Color.Black).border(1.dp, Line, RoundedCornerShape(12.dp))
                            .semantics { contentDescription = i.label; selected = on }.clickable { if (!on) confirm = i },
                    ) { Image(painterResource(i.foreground), null, Modifier.fillMaxSize()) }
                }
                repeat(5 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        HorizontalDivider(color = Line, thickness = 1.dp)
        Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row {
                Text("Accent colour", color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                Text(if (Look.accent.startsWith("#")) Look.accent.uppercase() else Look.accent, color = Muted, fontSize = 14.sp)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                for ((name, light, _) in Look.presets) Swatch(Brush.linearGradient(listOf(Color(light), Look.accentColor(name, onDark = false))), name, Look.accent == name) {
                    Look.accent = name; Look.save(context)
                }
                Swatch(Brush.sweepGradient(listOf(Color.Red, Color.Yellow, Color.Green, Color.Cyan, Color.Blue, Color.Magenta, Color.Red)),
                    "Any colour", Look.accent.startsWith("#")) { picker = true }
            }
        }

        Section("THIS PHONE")
        SettingRow("Name", phoneName(context)) { open("name") }

        Section("CONNECTIONS")
        SettingRow("Add device by IP") { open("ip") }

        Section("PLUGINS")
        val offAll by Features.off.collectAsState()
        val missingAll by Features.missing.collectAsState()
        val on = device?.let { d -> Features.all.count { it.first !in offAll[d.id].orEmpty() && it.first !in missingAll[d.id].orEmpty() } }
        // Plugins belong to one computer: open a device for them.
        SettingRow("Plugins", on?.let { "$it on" }, enabled = device != null) { open("plugins") }

        Section("HELP")
        SettingRow("Export logs") { exportLogs(context) }
        SettingRow("About", "0.1.0", mono = true) { open("about") }
        HorizontalDivider(color = Line, thickness = 1.dp)
    }

    confirm?.let { icon ->
        AlertDialog(
            onDismissRequest = { confirm = null },
            containerColor = Raised,
            title = { Text("Use ${icon.label}?", color = Fg) },
            text = { Text("Knit closes to change its icon. Open it again from the new one.", color = Muted) },
            confirmButton = { TextButton({ confirm = null; icon.select(context) }) { Text("Close now", color = Accent) } },
            dismissButton = { TextButton({ confirm = null }) { Text("Cancel", color = Fg) } },
        )
    }
    if (picker) AccentPicker(onDone = { picker = false })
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
        title = { Text("Accent colour", color = Fg) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(14.dp)).background(color))
                Text("Hue", color = Muted, fontSize = 13.sp, modifier = Modifier.padding(top = 8.dp))
                Slider(h, { h = it; fromSliders() }, valueRange = 0f..360f, colors = sliderColors)
                Text("Saturation", color = Muted, fontSize = 13.sp)
                Slider(s, { s = it; fromSliders() }, colors = sliderColors)
                Text("Brightness", color = Muted, fontSize = 13.sp)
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
                    modifier = Modifier.fillMaxWidth().border(1.dp, Line, RoundedCornerShape(12.dp)).padding(14.dp).semantics { contentDescription = "Hex colour" },
                )
            }
        },
        confirmButton = {
            TextButton({ Look.accent = String.format("#%06X", color.toArgb() and 0xFFFFFF); Look.save(context); onDone() }) { Text("Use", color = Accent) }
        },
        dismissButton = { TextButton(onDone) { Text("Cancel", color = Fg) } },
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
    Page("Name", onBack) {
        Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Field(name, { name = it }, "Shown on your computer")
            Primary("Save", Modifier.fillMaxWidth()) {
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
private fun Field(value: String, onChange: (String) -> Unit, hint: String, keyboard: KeyboardOptions = KeyboardOptions.Default) {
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
    // Deleted, with Undo for a few seconds.
    fun remove(a: String) {
        saved = saved - a; Addresses.save(context, saved)
        scope.launch {
            snack.currentSnackbarData?.dismiss()
            if (snack.showSnackbar("Deleted $a", "Undo", duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) {
                saved = saved + a; Addresses.save(context, saved); Link.send("connect $a")
            }
        }
    }
    Box(Modifier.fillMaxSize()) {
    Page("Add device by IP", onBack) {
        // One slim field; the arrow (or the keyboard's Go) adds it.
        Row(
            Modifier.padding(horizontal = 20.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp))
                .padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f).padding(vertical = 16.dp)) {
                if (host.isEmpty()) Text("IP address or host name", color = Muted, fontSize = 16.sp)
                BasicTextField(host, { host = it.trim() }, textStyle = TextStyle(color = Fg, fontSize = 16.sp), cursorBrush = SolidColor(Accent),
                    singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = { add() }),
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = "IP address or host name" })
            }
            if (host.isNotEmpty()) IconButton(Icons.UP_ARROW, "Add", { add() }, Accent)
        }
        if (saved.isNotEmpty()) {
            Section("SAVED")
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
                Text("Delete", color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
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
                    DropdownMenuItem({ Text("Delete", color = Fg) }, { menu = false; onDelete() })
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
    Page("About", onBack) {
        Column(Modifier.fillMaxWidth().padding(vertical = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.size(96.dp).clip(RoundedCornerShape(24.dp)).background(Color.Black).border(1.dp, Line, RoundedCornerShape(24.dp))) {
                Image(painterResource(Look.icon.foreground), null, Modifier.fillMaxSize())
            }
            Spacer(Modifier.height(16.dp))
            Text("Knit", color = Fg, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.sp)
            Text("0.1.0", color = Muted, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
        }
        Section("CREDITS")
        SettingRow("Harshul Kala", "Maintainer and developer", onClick = null)
        SettingRow("Navya TS", "App logo", onClick = null)
        Section("PROJECT")
        SettingRow("Source code") { open(REPO) }
        SettingRow("Report a bug") { open("$REPO/issues") }
        HorizontalDivider(color = Line, thickness = 1.dp)
    }
}
