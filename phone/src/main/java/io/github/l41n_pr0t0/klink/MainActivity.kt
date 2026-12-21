package io.github.l41n_pr0t0.klink

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import android.widget.Toast
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

internal val Black = Color(0xFF000000)
internal val White = Color(0xFFFFFFFF)
internal val Muted = Color(0xFF8A8A8A)
internal val Line = Color(0xFF1F1F1F)
internal val Pink = Color(0xFFE0218A)

/** Pairing on screen: [incoming] waits for Accept or Reject here; otherwise the other side accepts. */
private data class Pairing(val id: String, val key: String, val name: String, val incoming: Boolean)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startForegroundService(Intent(this, KlinkService::class.java))
        setContent { App() }
    }
}

@Composable
private fun App() {
    var devices by remember { mutableStateOf(emptyList<Device>()) }
    var pairing by remember { mutableStateOf<Pairing?>(null) }
    var open by remember { mutableStateOf<String?>(null) }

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
                is Event.Other -> {
                    val word = line.substringBefore(' ')
                    if (word in setOf("paired", "unpaired", "pair-failed", "pair-rejected")) pairing = null
                    if (word in setOf("link-up", "paired", "unpaired", "connected", "disconnected")) Link.send("devices")
                }
                else -> {}
            }
        }
    }
    LaunchedEffect(Unit) {
        while (true) { Link.send("devices"); delay(3000) }
    }

    Box(Modifier.fillMaxSize().background(Black).safeDrawingPadding()) {
        val p = pairing
        val device = devices.find { it.id == open }
        when {
            p != null -> PairScreen(p, onAccept = { Link.send("accept ${p.id}"); pairing = null },
                onReject = { Link.send("reject ${p.id}"); pairing = null })
            device != null -> DeviceScreen(device, onBack = { open = null })
            else -> DevicesScreen(devices, onOpen = { d ->
                if (d.paired) open = d.id else Link.send("pair ${d.id}")
            })
        }
    }
}

@Composable
private fun Title(text: String) =
    Text(text, color = White, fontSize = 34.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 24.dp, vertical = 20.dp))

@Composable
internal fun Label(text: String) =
    Text(text, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = 1.5.sp,
        modifier = Modifier.padding(start = 24.dp, top = 20.dp, bottom = 8.dp))

@Composable
private fun DevicesScreen(devices: List<Device>, onOpen: (Device) -> Unit) {
    val paired = devices.filter { it.paired }
    val nearby = devices.filter { !it.paired && it.reachable }
    LazyColumn(Modifier.fillMaxSize()) {
        item { Title("Devices") }
        if (paired.isNotEmpty()) item { Label("PAIRED") }
        items(paired, key = { it.id }) { DeviceRow(it, onOpen) }
        item { Label("NEARBY") }
        items(nearby, key = { "n" + it.id }) { DeviceRow(it, onOpen) }
        if (nearby.isEmpty()) item {
            Text("Searching…", color = Muted, fontSize = 15.sp, modifier = Modifier.padding(horizontal = 24.dp, vertical = 12.dp))
        }
    }
}

@Composable
private fun DeviceRow(d: Device, onOpen: (Device) -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable { onOpen(d) }.padding(horizontal = 24.dp, vertical = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(if (d.reachable) Pink else Line))
        Spacer(Modifier.size(16.dp))
        Text(d.name, color = White, fontSize = 18.sp, modifier = Modifier.weight(1f))
        d.battery?.let { Text("$it%", color = Muted, fontFamily = FontFamily.Monospace, fontSize = 13.sp) }
    }
    HorizontalDivider(color = Line, thickness = 1.dp, modifier = Modifier.padding(start = 24.dp))
}

@Composable
private fun DeviceScreen(d: Device, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Text("←", color = White, fontSize = 26.sp, modifier = Modifier.clickable(onClick = onBack).padding(20.dp))
        Text(d.name, color = White, fontSize = 34.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 24.dp))
        Text(
            if (d.reachable) listOfNotNull("Connected", d.battery?.let { "$it%" }).joinToString(" · ") else "Not reachable",
            color = Muted, fontSize = 15.sp, modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp),
        )
        val context = LocalContext.current
        val files = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
            if (uris.isNotEmpty()) Thread { Send.files(context, d.id, uris) }.start()
        }
        val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
            if (tree != null) Thread { Send.folder(context, d.id, tree) }.start()
        }
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Tile("Ping", enabled = d.reachable, modifier = Modifier.weight(1f)) { Link.send("ping ${d.id}") }
                Tile("Ring", enabled = d.reachable, modifier = Modifier.weight(1f)) { Link.send("find ${d.id}") }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Tile("Files", enabled = true, modifier = Modifier.weight(1f)) { files.launch("*/*") }
                Tile("Folder", enabled = true, modifier = Modifier.weight(1f)) { folder.launch(null) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Tile("Clipboard", enabled = d.reachable, modifier = Modifier.weight(1f)) {
                    if (!Send.clipboard(context)) Toast.makeText(context, "Clipboard is empty", Toast.LENGTH_SHORT).show()
                }
                Spacer(Modifier.weight(1f))
            }
        }
        Control.Tiles(d)
        PhoneData.Tiles(d)
        MediaScreen.Tiles(d)
        NotificationAccess()
        Spacer(Modifier.height(24.dp))
        Text("Unpair", color = Muted, fontSize = 15.sp,
            modifier = Modifier.clickable { Link.send("unpair ${d.id}"); onBack() }.padding(24.dp))
    }
}

/** Notifications reach the computer once Android's notification access is on. */
@Composable
private fun NotificationAccess() {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(Notifications.allowed(context)) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.currentStateFlow.collect { if (it == Lifecycle.State.RESUMED) allowed = Notifications.allowed(context) }
    }
    if (allowed) return
    Row(
        Modifier.fillMaxWidth().clickable { context.startActivity(Notifications.askIntent()) }.padding(horizontal = 24.dp, vertical = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Notifications", color = White, fontSize = 16.sp, modifier = Modifier.weight(1f))
        Text("Allow", color = Pink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
internal fun Tile(text: String, enabled: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier.height(96.dp).clip(RoundedCornerShape(20.dp)).border(1.dp, Line, RoundedCornerShape(20.dp))
            .clickable(enabled = enabled, onClick = onClick).padding(16.dp),
        contentAlignment = Alignment.BottomStart,
    ) {
        Text(text, color = if (enabled) White else Muted, fontSize = 17.sp, fontWeight = FontWeight.Medium)
    }
}

@Composable
private fun PairScreen(p: Pairing, onAccept: () -> Unit, onReject: () -> Unit) {
    BackHandler(onBack = onReject)
    Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("PAIRING", color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = 1.5.sp)
        Spacer(Modifier.height(12.dp))
        Text(p.name, color = White, fontSize = 24.sp, fontWeight = FontWeight.Medium)
        Spacer(Modifier.height(32.dp))
        Text(p.key, color = Pink, fontFamily = FontFamily.Monospace, fontSize = 44.sp, fontWeight = FontWeight.Bold, letterSpacing = 4.sp)
        Spacer(Modifier.height(48.dp))
        if (p.incoming) {
            Button("Accept", filled = true, onClick = onAccept)
            Spacer(Modifier.height(12.dp))
            Button("Reject", filled = false, onClick = onReject)
        } else {
            Button("Cancel", filled = false, onClick = onReject)
        }
    }
}

@Composable
private fun Button(text: String, filled: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.widthIn(max = 360.dp).fillMaxWidth().height(52.dp).clip(RoundedCornerShape(26.dp))
            .background(if (filled) White else Black).border(1.dp, if (filled) White else Line, RoundedCornerShape(26.dp))
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = if (filled) Black else White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
    }
}
