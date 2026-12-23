package io.github.l41n_pr0t0.klink

import android.provider.Settings
import android.os.Environment
import android.os.Build
import android.Manifest.permission
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner

/** One small tile of the device page. */
private class Small(val label: String, val icon: String, val sub: String? = null, val needsLink: Boolean = true, val onClick: () -> Unit)

/** The device page (ADR-037): name and state, Send files, three big tiles, Run command, small tiles. */
@Composable
fun DevicePage(d: Device, onBack: () -> Unit, onSend: () -> Unit, onSettings: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    fun open(mode: String) = context.startActivity(
        Intent(context, ControlActivity::class.java).putExtra("mode", mode).putExtra("device", d.id).putExtra("name", d.name),
    )
    val usb by MediaScreen.usb.collectAsState()
    val here by MediaScreen.soundHere.collectAsState()
    val both by MediaScreen.soundBoth.collectAsState()
    val sending by PhoneSoundService.sending.collectAsState()
    var soundMenu by remember { mutableStateOf(false) }
    val players by MediaScreen.players.collectAsState()
    val commands by Control.commands.collectAsState()
    LaunchedEffect(d.id, d.reachable) { if (d.reachable) Link.send("commands ${d.id}") }
    LaunchedEffect(d.id) { Link.send("features ${d.id}") }
    val offAll by Features.off.collectAsState()
    val off = offAll[d.id].orEmpty()
    val missingAll by Features.missing.collectAsState()
    val missing = missingAll[d.id].orEmpty()
    fun has(key: String) = key !in off && key !in missing

    val small = buildList {
        if (has("clipboard")) add(Small("Clipboard", Icons.CLIPBOARD) {
            if (!Send.clipboard(context, d.id)) Toast.makeText(context, "Clipboard is empty", Toast.LENGTH_SHORT).show()
        })
        if (!has("mirror")) Unit
        else if (usb.mirroring) add(Small("Stop mirroring", Icons.STOP) { MediaScreen.usbAction(d.id, "stop") })
        else {
            if (usb.usb) add(Small("Mirror", Icons.MIRROR) { MediaScreen.usbAction(d.id, "mirror") })
            if (usb.wifi) add(Small("Mirror", Icons.MIRROR, "Over Wi-Fi") { MediaScreen.usbAction(d.id, "wifi") })
            if (usb.usb) add(Small("Camera", Icons.CAMERA) { MediaScreen.usbAction(d.id, "camera") })
        }
        if (has("sound")) add(Small("Sound", Icons.PHONE_SOUND, when {
            sending == d.id -> "On computer"
            here && both -> "Both"
            here -> "On phone"
            else -> "Off"
        }) { soundMenu = true })
        if (has("find")) add(Small("Ring computer", Icons.BELL) { Link.send("find ${d.id}") })
        val playing = players.values.firstOrNull { it.device == d.id && it.playing }
        if (has("media")) add(Small("Media", Icons.MUSIC, playing?.title?.ifBlank { null } ?: "Nothing playing") {
            context.startActivity(Intent(context, MediaScreenActivity::class.java).putExtra("device", d.id))
        })
        if (has("gamepad")) add(Small("Gamepad", Icons.GAMEPAD) { open("gamepad") })
        if (has("tv") && has("remote-input")) add(Small("TV remote", Icons.TV) { open("tv") })
    }

    // This phone's sound needs Android's consent each time; asked from here, which outlives the menu.
    val capture = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val data = r.data
        if (r.resultCode == android.app.Activity.RESULT_OK && data != null) PhoneSoundService.start(context, d.id, r.resultCode, data)
    }
    fun askCapture() = capture.launch(context.getSystemService(android.media.projection.MediaProjectionManager::class.java).createScreenCaptureIntent())
    val mic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok -> if (ok) askCapture() }
    if (soundMenu) SoundMenu(d.id, here, both, sending == d.id, onPhoneSound = {
        if (android.os.Build.VERSION.SDK_INT < 29) Toast.makeText(context, "Needs Android 10", Toast.LENGTH_SHORT).show()
        else if (context.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) == android.content.pm.PackageManager.PERMISSION_GRANTED) askCapture()
        else mic.launch(android.Manifest.permission.RECORD_AUDIO)
    }) { soundMenu = false }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
        Row(Modifier.fillMaxWidth().height(64.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            IconButton(Icons.BACK, "All devices", onBack)
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(Icons.GEAR, "Settings", onSettings)
                DeviceMenu(d, onUnpair = onBack)
            }
        }
        Row(Modifier.padding(start = 4.dp, bottom = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(56.dp).clip(RoundedCornerShape(18.dp)).background(Raised), contentAlignment = Alignment.Center) {
                Glyph(DeviceLook.icon(d.id), DeviceLook.color(d.id))
            }
            Spacer(Modifier.size(14.dp))
            Column {
                Text(d.name, color = Fg, fontSize = 26.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.5).sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.height(4.dp))
                Status(d)
            }
        }
        if (has("share")) {
            Primary("Send files", Modifier.fillMaxWidth(), icon = Icons.UP_ARROW, height = 72.dp, onClick = onSend)
            Spacer(Modifier.height(10.dp))
        }
        BoxWithConstraints {
            val wide = maxWidth >= 600.dp
            val on = d.reachable
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                val big = listOfNotNull(
                    Triple("Remote input", Icons.INPUT, "touchpad").takeIf { has("remote-input") },
                    Triple("Drawing tablet", Icons.PEN, "draw").takeIf { has("drawing") },
                    Triple("Presentation", Icons.SLIDES, "present").takeIf { has("presentation") },
                )
                if (wide || big.size < 3) {
                    if (big.isNotEmpty()) Row(Modifier.height(if (wide) 140.dp else 104.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        for ((label, icon, mode) in big) Big(label, icon, on, Modifier.weight(1f).fillMaxHeight()) { open(mode) }
                    }
                } else {
                    Row(Modifier.height(218.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Big("Remote input", Icons.INPUT, on, Modifier.weight(1f).fillMaxHeight()) { open("touchpad") }
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            Big("Drawing tablet", Icons.PEN, on, Modifier.fillMaxWidth().weight(1f)) { open("draw") }
                            Big("Presentation", Icons.SLIDES, on, Modifier.fillMaxWidth().weight(1f)) { open("present") }
                        }
                    }
                }
                if (has("run-command")) RunCard(d, commands[d.id].orEmpty(), onAll = { open("commands") })
                for (row in small.chunked(if (wide) 4 else 2)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        for (t in row) SmallTile(t, on || !t.needsLink, Modifier.weight(1f))
                        repeat((if (wide) 4 else 2) - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
        Permissions()
        Spacer(Modifier.height(20.dp))
    }
}

private val TileShape = RoundedCornerShape(22.dp)

private fun Modifier.tile(enabled: Boolean, onClick: () -> Unit) =
    clip(TileShape).background(Surface).border(1.dp, Line, TileShape).clickable(enabled = enabled, onClick = onClick)

@Composable
private fun Big(label: String, icon: String, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Column(modifier.tile(enabled, onClick).alpha(if (enabled) 1f else 0.45f).padding(16.dp), verticalArrangement = Arrangement.SpaceBetween) {
        Glyph(icon)
        Text(label, color = Fg, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun SmallTile(t: Small, enabled: Boolean, modifier: Modifier) {
    Row(
        modifier.height(64.dp).tile(enabled, t.onClick).alpha(if (enabled) 1f else 0.45f).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(t.icon)
        Spacer(Modifier.size(12.dp))
        Column {
            Text(t.label, color = Fg, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            t.sub?.let { Text(it, color = Muted, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
    }
}

/** Run command: the first few of the computer's commands as chips, All opens the list. */
@Composable
private fun RunCard(d: Device, list: List<RunCommand>, onAll: () -> Unit) {
    val activity = LocalContext.current as ComponentActivity
    Column(
        Modifier.fillMaxWidth().clip(TileShape).background(Surface).border(1.dp, Line, TileShape)
            .alpha(if (d.reachable) 1f else 0.45f).padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Run command", color = Fg, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            Text("All", color = Accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable(enabled = d.reachable, onClick = onAll).padding(6.dp))
        }
        if (list.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (c in list) {
                Text(
                    c.name, color = Fg, fontSize = 14.sp, fontWeight = FontWeight.Medium,
                    modifier = Modifier.height(40.dp).clip(RoundedCornerShape(20.dp)).background(Raised).border(1.dp, Line, RoundedCornerShape(20.dp))
                        .clickable(enabled = d.reachable) { if (!runCommand(activity, d.id, c)) onAll() }
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                )
            }
        }
    }
}

/** Features that need a permission collapse into one line. */
@Composable
private fun Permissions() {
    val context = LocalContext.current
    fun missingData() = PhoneData.PERMISSIONS.filter { !PhoneData.allowed(context, it) }
    var data by remember { mutableStateOf(missingData()) }
    // Browsing this phone from the computer needs All files access (Android 11+).
    fun noFiles() = Build.VERSION.SDK_INT >= 30 && !Environment.isExternalStorageManager()
    var files by remember { mutableStateOf(noFiles()) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.currentStateFlow.collect {
            if (it == Lifecycle.State.RESUMED) { data = missingData(); files = noFiles() }
        }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { data = missingData(); PhoneData.watch() }
    // Contacts, calls (phone state and call log count as one), browsing files.
    val features = listOf(
        permission.READ_CONTACTS in data,
        permission.READ_PHONE_STATE in data || permission.READ_CALL_LOG in data,
        files,
    ).count { it }
    if (features == 0) return
    Row(
        Modifier.fillMaxWidth().padding(top = 16.dp).clip(RoundedCornerShape(16.dp)).clickable {
            when {
                data.isNotEmpty() -> ask.launch(PhoneData.PERMISSIONS)
                else -> context.startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}")))
            }
        }.padding(horizontal = 8.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(if (features == 1) "1 more feature needs a permission" else "$features more features need a permission",
            color = Muted, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Text("Review", color = Accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
    }
}

// ---- Send (LocalSend's idea: pick, then tap a computer) ---------------------------------------

private sealed interface Picked {
    data class Files(val uris: List<Uri>, val label: String) : Picked
    data class Folder(val tree: Uri, val label: String) : Picked
    data object Clipboard : Picked
}

@Composable
fun SendScreen(devices: List<Device>, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    var picked by remember { mutableStateOf<Picked?>(null) }
    // Files sent of the batch, per computer: the core says "sent file" for each.
    var progress by remember { mutableStateOf<Map<String, Pair<Int, Int>>>(emptyMap()) }
    LaunchedEffect(Unit) {
        Link.events.collect { line ->
            val w = line.split(' ')
            if (w.size >= 3 && w[0] == "sent" && w[1] == "file") {
                progress[w[2]]?.let { (done, all) -> progress = progress + (w[2] to ((done + 1).coerceAtMost(all) to all)) }
            }
        }
    }
    fun names(n: Int, what: String) = if (n == 1) "1 $what" else "$n ${what}s"
    val files = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        if (uris.isNotEmpty()) picked = Picked.Files(uris, names(uris.size, "file"))
    }
    val media = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { uris ->
        if (uris.isNotEmpty()) picked = Picked.Files(uris, names(uris.size, "photo or video").replace("photo or videos", "photos and videos"))
    }
    val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) picked = Picked.Folder(tree, Uri.decode(tree.lastPathSegment ?: "").substringAfterLast(':').substringAfterLast('/').ifEmpty { "Folder" })
    }

    fun send(d: Device) {
        when (val p = picked ?: return) {
            is Picked.Files -> {
                progress = progress + (d.id to (0 to p.uris.size))
                Thread { Send.files(context, d.id, p.uris) }.start()
            }
            is Picked.Folder -> Thread { Send.folder(context, d.id, p.tree) }.start()
            Picked.Clipboard -> if (!Send.clipboard(context)) Toast.makeText(context, "Clipboard is empty", Toast.LENGTH_SHORT).show()
        }
    }

    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        Box(Modifier.padding(start = 0.dp)) { TopBar("Send", onBack) }
        Text("Selection", color = Muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 8.dp))
        Row(Modifier.padding(top = 10.dp, bottom = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Pick("File", Icons.FILE, Modifier.weight(1f)) { files.launch("*/*") }
            Pick("Folder", Icons.FOLDER, Modifier.weight(1f)) { folder.launch(null) }
            Pick("Media", Icons.MEDIA, Modifier.weight(1f)) {
                media.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
            }
            Pick("Clipboard", Icons.CLIPBOARD, Modifier.weight(1f)) { picked = Picked.Clipboard }
        }
        picked?.let { p ->
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(18.dp))
                    .padding(start = 14.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Glyph(when (p) { is Picked.Files -> Icons.FILE; is Picked.Folder -> Icons.FOLDER; Picked.Clipboard -> Icons.CLIPBOARD }, Muted, 20.dp)
                Spacer(Modifier.size(12.dp))
                Text(when (p) { is Picked.Files -> p.label; is Picked.Folder -> p.label; Picked.Clipboard -> "Clipboard" },
                    color = Fg, fontSize = 14.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                IconButton(Icons.CLOSE, "Clear selection", { picked = null })
            }
        }
        Row(Modifier.padding(top = 24.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Nearby", color = Muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            IconButton(Icons.REFRESH, "Look again", { Link.send("refresh") }, Muted)
        }
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            for (d in devices.filter { it.paired && it.reachable }) {
                val ready = picked != null
                Column(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(20.dp))
                        .clickable(enabled = ready) { send(d) }.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(Raised), contentAlignment = Alignment.Center) {
                            Glyph(DeviceLook.icon(d.id), DeviceLook.color(d.id))
                        }
                        Spacer(Modifier.size(12.dp))
                        Text(d.name, color = if (ready) Fg else Muted, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                    }
                    progress[d.id]?.let { (done, all) ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Bar(done.toFloat() / all, Modifier.weight(1f))
                            Spacer(Modifier.size(10.dp))
                            Text("$done/$all", color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Pick(label: String, icon: String, modifier: Modifier, onClick: () -> Unit) {
    Column(
        modifier.height(76.dp).clip(RoundedCornerShape(18.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(18.dp)).clickable(onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
    ) {
        Glyph(icon)
        Text(label, color = Fg, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
internal fun Bar(fraction: Float, modifier: Modifier, height: Dp = 4.dp) {
    Box(modifier.height(height).clip(RoundedCornerShape(height / 2)).background(Raised)) {
        Box(Modifier.fillMaxWidth(fraction.coerceIn(0f, 1f)).height(height).background(Accent))
    }
}

/** Where sound plays: off, the computer's on this phone, this phone's on the computer, or the
 *  computer's on both, the computer held back to play in time with the phone. */
@Composable
private fun SoundMenu(id: String, here: Boolean, both: Boolean, sending: Boolean, onPhoneSound: () -> Unit, onDone: () -> Unit) {
    val context = LocalContext.current
    var delay by remember { mutableIntStateOf(Opt.int(id, "sound_delay", 250)) }
    val current = when { sending -> 2; here && both -> 3; here -> 1; else -> 0 }
    fun pick(i: Int) {
        if (i != 2) PhoneSoundService.stop(context)
        when (i) {
            0 -> if (here) MediaScreen.soundHere(id, false)
            1 -> MediaScreen.soundHere(id, true)
            2 -> {
                if (here) MediaScreen.soundHere(id, false)
                onPhoneSound()
            }
            3 -> MediaScreen.soundHere(id, true, delay)
        }
        if (i != 3) onDone()
    }
    AlertDialog(
        onDismissRequest = onDone,
        containerColor = Raised,
        title = { Text("Sound", color = Fg) },
        text = {
            Column {
                listOf("Off", "Computer → phone", "Phone → computer", "Both, in sync").forEachIndexed { i, label ->
                    Row(Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(12.dp)).clickable { pick(i) }.padding(horizontal = 8.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Text(label, color = Fg, fontSize = 16.sp, modifier = Modifier.weight(1f))
                        if (i == current) Glyph(Icons.CHECK, Accent, 20.dp)
                    }
                }
                if (current == 3) {
                    Text("Computer delay  $delay ms", color = Muted, fontSize = 13.sp, modifier = Modifier.padding(start = 8.dp, top = 8.dp))
                    androidx.compose.material3.Slider(
                        value = delay.toFloat(), onValueChange = { delay = (it / 10).toInt() * 10 }, valueRange = 0f..800f,
                        onValueChangeFinished = { Opt.put(id, "sound_delay", delay); MediaScreen.soundHere(id, true, delay) },
                        colors = androidx.compose.material3.SliderDefaults.colors(thumbColor = Accent, activeTrackColor = Accent),
                    )
                }
            }
        },
        confirmButton = { TextButton(onDone) { Text("Done", color = Accent) } },
    )
}
