package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.app.KeyguardManager
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.Color
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.key
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.gestures.detectDragGestures

private const val DRAG = "M8 6h.01M8 12h.01M8 18h.01M16 6h.01M16 12h.01M16 18h.01"

private const val UNLOCKED = "M5 11h14v10H5zM7 11V7a5 5 0 0 1 9.9-1"

/** A command's icon from what it does: Lock, Unlock, or any other. */
fun commandIcon(c: RunCommand): String = when {
    c.key == "unlock" || c.name.contains("unlock", ignoreCase = true) -> UNLOCKED
    c.key == "lock" || c.name.contains("lock", ignoreCase = true) -> Icons.LOCK
    else -> Icons.TERMINAL
}

/** Runs [c], asking for the phone's lock when it is locked. False when only the list screen can ask (Android 8). */
fun runCommand(activity: ComponentActivity, id: String, c: RunCommand): Boolean {
    if (!c.biometric) { Link.send("run $id ${c.key}"); return true }
    var ok = true
    authenticate(activity, c.name, onOk = { Link.send("run $id ${c.key}") }, legacy = { ok = false })
    return ok
}

/** Run command: each row is an icon and the name; + opens the computer's command settings. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CommandsScreen(id: String, activity: ComponentActivity) {
    val all by Control.commands.collectAsState()
    var list by remember(all[id]) { mutableStateOf(all[id].orEmpty()) }
    var dragging by remember { mutableStateOf<String?>(null) }
    var dragY by remember { mutableFloatStateOf(0f) }
    val rowPx = with(LocalDensity.current) { 69.dp.toPx() }
    var more by remember { mutableStateOf(false) }
    var pending by remember { mutableStateOf<String?>(null) }
    var menu by remember { mutableStateOf<String?>(null) }
    val confirm = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        if (r.resultCode == Activity.RESULT_OK) pending?.let { Link.send("run $id $it") }
        pending = null
    }
    LaunchedEffect(id) { Link.send("commands $id") }

    fun run(c: RunCommand) {
        if (!c.biometric) return Link.send("run $id ${c.key}")
        authenticate(activity, c.name, onOk = { Link.send("run $id ${c.key}") }, legacy = { intent ->
            pending = c.key; confirm.launch(intent)
        })
    }

    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        TopBar(stringResource(R.string.run_command), activity::finish) {
            IconButton(Icons.PLUS, stringResource(R.string.add_command), { Link.send("run-setup $id") })
            Box {
                IconButton(Icons.MORE, stringResource(R.string.more), { more = true })
                DropdownMenu(more, { more = false }, containerColor = Raised) {
                    // Lock, Unlock and Ping, back on the computer if they were deleted.
                    DropdownMenuItem({ Text(stringResource(R.string.restore_commands), color = Fg) }, {
                        more = false; Link.send("run-restore $id"); Link.send("commands $id")
                    })
                }
            }
        }
        Column(Modifier.padding(top = 8.dp).verticalScroll(rememberScrollState())) {
            for (c in list) key(c.key) {
                val lifted = dragging == c.key
                val move = stringResource(R.string.move_command, c.name)
                Column(Modifier.zIndex(if (lifted) 1f else 0f).graphicsLayer { translationY = if (lifted) dragY else 0f }
                    .background(if (lifted) Raised else Color.Transparent)) {
                Row(
                    Modifier.fillMaxWidth().height(68.dp)
                        .combinedClickable(onClick = { run(c) }, onLongClick = { menu = c.key })
                        .padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(Raised), contentAlignment = Alignment.Center) {
                        Glyph(commandIcon(c), Fg, 20.dp)
                    }
                    Spacer(Modifier.size(14.dp))
                    Text(c.name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                    // Long press: delete it on the computer.
                    Box {
                        DropdownMenu(expanded = menu == c.key, onDismissRequest = { menu = null }, containerColor = Raised) {
                            DropdownMenuItem(text = { Text(stringResource(R.string.delete), color = Fg) }, onClick = { Link.send("run-remove $id ${c.key}"); menu = null })
                        }
                    }
                    // Drag the handle to move the command; the order is kept on this phone.
                    Box(
                        Modifier.size(44.dp).semantics { contentDescription = move }.pointerInput(c.key) {
                            detectDragGestures(
                                onDragStart = { dragging = c.key; dragY = 0f },
                                onDragEnd = { dragging = null; dragY = 0f; Link.send("run-order $id ${list.joinToString(" ") { it.key }}") },
                                onDragCancel = { dragging = null; dragY = 0f },
                            ) { change, d ->
                                change.consume()
                                dragY += d.y
                                val i = list.indexOfFirst { it.key == c.key }
                                val to = when { dragY > rowPx / 2 && i < list.lastIndex -> i + 1; dragY < -rowPx / 2 && i > 0 -> i - 1; else -> i }
                                if (to != i) {
                                    list = list.toMutableList().apply { add(to, removeAt(i)) }
                                    dragY -= (to - i) * rowPx
                                }
                            }
                        },
                        contentAlignment = Alignment.Center,
                    ) { Glyph(DRAG, Muted, 20.dp) }
                }
                HorizontalDivider(color = Line, thickness = 1.dp)
                }
            }
        }
    }
}

/**
 * The phone's own lock: fingerprint/face or PIN (BiometricPrompt, Android 9+), or the lock
 * screen's confirm screen before that, given to [legacy] to start. No lock set: runs at once.
 */
private fun authenticate(activity: ComponentActivity, title: String, onOk: () -> Unit, legacy: (android.content.Intent) -> Unit) {
    val keyguard = activity.getSystemService(KeyguardManager::class.java)
    if (!keyguard.isDeviceSecure) return onOk()
    if (Build.VERSION.SDK_INT < 29) {
        @Suppress("DEPRECATION")
        keyguard.createConfirmDeviceCredentialIntent(title, null)?.let(legacy) ?: onOk()
        return
    }
    val b = BiometricPrompt.Builder(activity).setTitle(title)
    if (Build.VERSION.SDK_INT >= 30) b.setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
    else @Suppress("DEPRECATION") b.setDeviceCredentialAllowed(true)
    b.build().authenticate(CancellationSignal(), activity.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = onOk()
    })
}
