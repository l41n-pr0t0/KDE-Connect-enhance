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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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

/** Run command: the computer's commands; a locked one needs the phone's fingerprint, face or PIN first. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CommandsScreen(id: String, activity: ComponentActivity) {
    val all by Control.commands.collectAsState()
    val list = all[id].orEmpty()
    val prefs = remember { activity.getSharedPreferences("run-locked", Activity.MODE_PRIVATE) }
    var locked by remember { mutableStateOf(prefs.getStringSet(id, emptySet())!!.toSet()) }
    var pending by remember { mutableStateOf<String?>(null) }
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

    LazyColumn(Modifier.fillMaxSize()) {
        item { Label("COMMANDS") }
        items(list, key = { it.key }) { c ->
            Row(
                Modifier.fillMaxWidth()
                    .combinedClickable(onClick = { run(c) }, onLongClick = {
                        locked = if (c.key in locked) locked - c.key else locked + c.key
                        prefs.edit().putStringSet(id, locked).apply()
                    })
                    .padding(horizontal = 24.dp, vertical = 18.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(c.name, color = White, fontSize = 18.sp, modifier = Modifier.weight(1f))
                if (c.biometric || c.key in locked) Text("Locked", color = Pink, fontSize = 13.sp)
            }
            HorizontalDivider(color = Line, thickness = 1.dp, modifier = Modifier.padding(start = 24.dp))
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
