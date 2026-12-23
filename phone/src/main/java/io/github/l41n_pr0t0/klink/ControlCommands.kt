package io.github.l41n_pr0t0.klink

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

/** Commands the user locked with a long press: they need the phone's lock first, like biometric ones. */
private fun lockedSet(activity: ComponentActivity, id: String): Set<String> =
    activity.getSharedPreferences("run-locked", Activity.MODE_PRIVATE).getStringSet(id, emptySet())!!.toSet()

/** Runs [c], asking for the phone's lock when it is locked. False when only the list screen can ask (Android 8). */
fun runCommand(activity: ComponentActivity, id: String, c: RunCommand): Boolean {
    if (!c.biometric && c.key !in lockedSet(activity, id)) { Link.send("run $id ${c.key}"); return true }
    var ok = true
    authenticate(activity, c.name, onOk = { Link.send("run $id ${c.key}") }, legacy = { ok = false })
    return ok
}

/** Run command: each row is an icon and the name; + opens the computer's command settings. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CommandsScreen(id: String, activity: ComponentActivity) {
    val all by Control.commands.collectAsState()
    val list = all[id].orEmpty()
    val prefs = remember { activity.getSharedPreferences("run-locked", Activity.MODE_PRIVATE) }
    var locked by remember { mutableStateOf(lockedSet(activity, id)) }
    var pending by remember { mutableStateOf<String?>(null) }
    var menu by remember { mutableStateOf<String?>(null) }
    val confirm = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        if (r.resultCode == Activity.RESULT_OK) pending?.let { Link.send("run $id $it") }
        pending = null
    }
    LaunchedEffect(id) { Link.send("commands $id") }

    fun run(c: RunCommand) {
        if (!c.biometric && c.key !in locked) return Link.send("run $id ${c.key}")
        authenticate(activity, c.name, onOk = { Link.send("run $id ${c.key}") }, legacy = { intent ->
            pending = c.key; confirm.launch(intent)
        })
    }

    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        TopBar("Run command", activity::finish) { IconButton(Icons.PLUS, "Add command", { Link.send("run-setup $id") }) }
        LazyColumn(Modifier.padding(top = 8.dp)) {
            items(list, key = { it.key }) { c ->
                Row(
                    Modifier.fillMaxWidth().height(68.dp)
                        .combinedClickable(onClick = { run(c) }, onLongClick = { menu = c.key })
                        .padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(Raised), contentAlignment = Alignment.Center) {
                        Glyph(if (c.biometric || c.key in locked) Icons.LOCK else Icons.TERMINAL, if (c.biometric || c.key in locked) Accent else Fg, 20.dp)
                    }
                    Spacer(Modifier.size(14.dp))
                    Text(c.name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                    // Long press: lock it behind the phone's lock, or delete it on the computer.
                    Box {
                        DropdownMenu(expanded = menu == c.key, onDismissRequest = { menu = null }, containerColor = Raised) {
                            if (!c.biometric) DropdownMenuItem(text = { Text(if (c.key in locked) "Unlock" else "Lock", color = Fg) }, onClick = {
                                locked = if (c.key in locked) locked - c.key else locked + c.key
                                prefs.edit().putStringSet(id, locked).apply()
                                menu = null
                            })
                            DropdownMenuItem(text = { Text("Delete", color = Fg) }, onClick = { Link.send("run-remove $id ${c.key}"); menu = null })
                        }
                    }
                }
                HorizontalDivider(color = Line, thickness = 1.dp)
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
