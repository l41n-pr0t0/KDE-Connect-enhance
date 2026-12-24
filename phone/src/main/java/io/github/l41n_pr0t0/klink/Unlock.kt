package io.github.l41n_pr0t0.klink

import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.view.View
import androidx.activity.ComponentActivity
import androidx.annotation.RequiresApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicSecureTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.TextObfuscationMode
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import java.io.File
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

/**
 * Unlocking a Windows computer with its password (ADR-060). The password is typed each time, or
 * kept here per computer. A kept one can only be sent, never seen: there is no way to show or copy
 * it, it is encrypted with a key that stays in the phone's secure hardware and works once per
 * fingerprint or face, a new fingerprint or face makes that key useless, and it is left out of
 * backups. Unpairing the computer deletes it.
 */
object Unlock {
    /** Whether the computer has Unlock turned on, and whether its screen is locked now. */
    data class State(val ready: Boolean, val locked: Boolean)

    private val statesFlow = MutableStateFlow<Map<String, State>>(emptyMap())
    /** Only computers that have Unlock (Windows) are in it. */
    val states: StateFlow<Map<String, State>> = statesFlow

    const val TYPE = 0
    const val BIOMETRIC = 1
    /** How to unlock this computer: [TYPE], [BIOMETRIC], or -1 before the first time. */
    fun how(device: String) = Opt.int(device, "unlock_how", -1)
    fun setHow(context: Context, device: String, how: Int) {
        Opt.put(device, "unlock_how", how)
        if (how != BIOMETRIC) delete(context, device)
    }

    fun onLine(context: Context, line: String) {
        parseUnlockState(line)?.let { (id, s) -> statesFlow.update { it + (id to s) } }
        if (line.startsWith("unpaired ")) {
            val id = line.substringAfter(' ')
            delete(context, id); Opt.put(id, "unlock_how", null)
            statesFlow.update { it - id }
        }
    }

    // ---- The kept password ----

    private const val STORE = "AndroidKeyStore"
    private const val CIPHER = "AES/GCM/NoPadding"
    private const val IV = 12
    private fun alias(device: String) = "unlock-$device"

    /** Not in backups, which would only carry what no other phone can decrypt. */
    private fun file(context: Context, device: String) =
        File(File(context.noBackupFilesDir, "unlock").apply { mkdirs() }, device.filter { it.isLetterOrDigit() || it == '-' || it == '_' })

    fun has(context: Context, device: String) = file(context, device).exists()

    fun delete(context: Context, device: String) {
        file(context, device).delete()
        try { KeyStore.getInstance(STORE).apply { load(null) }.deleteEntry(alias(device)) } catch (_: GeneralSecurityException) {}
    }

    /** Whether this phone has a fingerprint or face that may guard a key (Android's "strong" class). */
    fun possible(context: Context): Boolean = when {
        Build.VERSION.SDK_INT >= 30 ->
            context.getSystemService(BiometricManager::class.java)?.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS
        Build.VERSION.SDK_INT == 29 ->
            @Suppress("DEPRECATION") (context.getSystemService(BiometricManager::class.java)?.canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS)
        else -> false
    }

    private fun newKey(device: String): SecretKey {
        fun spec(strongBox: Boolean) = KeyGenParameterSpec.Builder(alias(device), KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            // Every use needs a fingerprint or face of its own; the phone's PIN is not enough.
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
            .apply {
                if (Build.VERSION.SDK_INT >= 30) setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                if (Build.VERSION.SDK_INT >= 28) setIsStrongBoxBacked(strongBox)
            }.build()
        fun make(strongBox: Boolean) = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run { init(spec(strongBox)); generateKey() }
        // The separate secure chip where there is one, else the processor's secure part.
        return try { make(true) } catch (_: GeneralSecurityException) { make(false) } catch (_: java.security.ProviderException) { make(false) }
    }

    private fun key(device: String) = KeyStore.getInstance(STORE).apply { load(null) }.getKey(alias(device), null) as SecretKey?

    /** Asks for a fingerprint or face, then keeps [password] for [device]. */
    fun keep(activity: ComponentActivity, device: String, title: String, password: String, onEnd: (Boolean) -> Unit) {
        if (Build.VERSION.SDK_INT < 29) return onEnd(false)
        val cipher = try {
            Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, newKey(device)); updateAAD(device.toByteArray()) }
        } catch (_: GeneralSecurityException) { return onEnd(false) } catch (_: java.security.ProviderException) { return onEnd(false) }
        prompt(activity, title, cipher, onCancel = { delete(activity, device); onEnd(false) }) { c ->
            val ok = try {
                file(activity, device).writeBytes(c.iv + c.doFinal(password.toByteArray())); true
            } catch (_: GeneralSecurityException) { false } catch (_: java.io.IOException) { false }
            if (!ok) delete(activity, device)
            onEnd(ok)
        }
    }

    /** Asks for a fingerprint or face, then gives the kept password to [use]. [gone]: it can't be read any more and is deleted. */
    fun use(activity: ComponentActivity, device: String, title: String, onCancel: () -> Unit, gone: () -> Unit, use: (String) -> Unit) {
        fun lost() { delete(activity, device); gone() }
        if (Build.VERSION.SDK_INT < 29) return lost()
        val blob: ByteArray
        val cipher = try {
            blob = file(activity, device).readBytes()
            if (blob.size <= IV) return lost()
            Cipher.getInstance(CIPHER).apply {
                // KeyPermanentlyInvalidatedException, once a fingerprint or face was added.
                init(Cipher.DECRYPT_MODE, key(device) ?: return lost(), GCMParameterSpec(128, blob, 0, IV))
                updateAAD(device.toByteArray())
            }
        } catch (_: GeneralSecurityException) { return lost() } catch (_: java.io.IOException) { return lost() }
        prompt(activity, title, cipher, onCancel) { c ->
            val password = try { String(c.doFinal(blob, IV, blob.size - IV)) } catch (_: GeneralSecurityException) { return@prompt lost() }
            use(password)
        }
    }

    @RequiresApi(29)
    private fun prompt(activity: ComponentActivity, title: String, cipher: Cipher, onCancel: () -> Unit, onOk: (Cipher) -> Unit) {
        val b = BiometricPrompt.Builder(activity).setTitle(title)
            .setNegativeButton(activity.getString(R.string.cancel), activity.mainExecutor) { _, _ -> onCancel() }
        if (Build.VERSION.SDK_INT >= 30) b.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
        b.build().authenticate(BiometricPrompt.CryptoObject(cipher), CancellationSignal(), activity.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                result.cryptoObject?.cipher?.let(onOk) ?: onCancel()
            }
            override fun onAuthenticationError(code: Int, message: CharSequence) = onCancel()
        })
    }
}

/** `unlock-state <device> ready=<bool> locked=<bool>`. */
fun parseUnlockState(line: String): Pair<String, Unlock.State>? {
    val w = line.split(' ')
    if (w[0] != "unlock-state" || w.size < 4) return null
    return w[1] to Unlock.State("ready=true" in w, "locked=true" in w)
}

/** The core's line that sends [password]: quoted, so that every character arrives as typed. */
fun unlockLine(device: String, password: String) = "unlock $device ${JSONObject.quote(password)}"

/** What each result of the core (RESULTS in desktop/klink/src/unlock.rs) says; "unlocked" says nothing. */
val UNLOCK_RESULTS = mapOf(
    "unlocked" to null,
    "wrong" to R.string.unlock_wrong,
    "locked-out" to R.string.unlock_locked_out,
    "not-locked" to R.string.unlock_not_locked,
    "not-ready" to R.string.unlock_not_ready,
    "wait" to R.string.unlock_wait,
    "busy" to R.string.unlock_failed,
    "failed" to R.string.unlock_failed,
)

private sealed interface Stage {
    data object Working : Stage
    data class Ask(val problem: Int?) : Stage
    data class Say(val text: Int) : Stage
    /** Unlocked with a typed password for the first time: how should the next time go? */
    data class Next(val password: String) : Stage
}

/** From the tap on Unlock to the open computer. */
@Composable
fun UnlockDialog(d: Device, onDone: () -> Unit) {
    val activity = LocalContext.current as ComponentActivity
    val title = stringResource(R.string.unlock_title, d.name)
    var stage by remember { mutableStateOf<Stage>(Stage.Working) }
    /** The password on its way, and whether it was the kept one. */
    var sent by remember { mutableStateOf<Pair<String, Boolean>?>(null) }

    fun begin() {
        if (Unlock.how(d.id) == Unlock.BIOMETRIC && Unlock.has(activity, d.id)) {
            Unlock.use(activity, d.id, title, onCancel = onDone, gone = { stage = Stage.Ask(R.string.unlock_changed) }) { sent = it to true }
        } else stage = Stage.Ask(null)
    }
    fun ended(code: String) {
        val (password, kept) = sent ?: return
        sent = null
        when {
            code == "unlocked" -> when {
                kept || !Unlock.possible(activity) -> onDone()
                Unlock.how(d.id) == Unlock.BIOMETRIC -> Unlock.keep(activity, d.id, title, password) { onDone() }
                Unlock.how(d.id) == Unlock.TYPE -> onDone()
                else -> stage = Stage.Next(password)
            }
            code == "wrong" && kept -> { Unlock.delete(activity, d.id); stage = Stage.Ask(R.string.unlock_changed) }
            code == "wrong" -> stage = Stage.Ask(R.string.unlock_wrong)
            else -> stage = Stage.Say(UNLOCK_RESULTS[code] ?: R.string.unlock_failed)
        }
    }

    // Asked first, so that no password is typed or sent for nothing.
    LaunchedEffect(d.id) {
        val state = withTimeoutOrNull(5_000) {
            Link.events.onSubscription { Link.send("unlock-state ${d.id}") }.first { parseUnlockState(it)?.first == d.id }
        }?.let(::parseUnlockState)?.second
        when {
            state == null -> stage = Stage.Say(R.string.unlock_failed)
            !state.ready -> stage = Stage.Say(R.string.unlock_not_ready)
            !state.locked -> stage = Stage.Say(R.string.unlock_not_locked)
            else -> begin()
        }
    }
    LaunchedEffect(sent) {
        val (password, _) = sent ?: return@LaunchedEffect
        stage = Stage.Working
        val prefix = "unlock-result ${d.id} "
        // The computer answers within 35 s.
        val line = withTimeoutOrNull(40_000) {
            Link.events.onSubscription { Link.send(unlockLine(d.id, password)) }.first { it.startsWith(prefix) }
        }
        ended(line?.removePrefix(prefix) ?: "failed")
    }

    // Kept out of screenshots, screen recordings and the recent apps list.
    val secure = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn)
    when (val s = stage) {
        Stage.Working -> AlertDialog(onDismissRequest = {}, containerColor = Raised, properties = secure,
            title = { Text(title, color = Fg) }, text = { Text(stringResource(R.string.unlocking), color = Muted, fontSize = 15.sp) },
            confirmButton = {}, dismissButton = { TextButton(onDone) { Text(stringResource(R.string.cancel), color = Fg) } })
        is Stage.Say -> AlertDialog(onDismissRequest = onDone, containerColor = Raised, properties = secure,
            title = { Text(title, color = Fg) }, text = { Text(stringResource(s.text), color = Fg, fontSize = 15.sp, lineHeight = 21.sp) },
            confirmButton = { TextButton(onDone) { Text(stringResource(R.string.done), color = Accent) } })
        is Stage.Ask -> AskPassword(title, s.problem, secure, onDone) { sent = it to false }
        is Stage.Next -> AlertDialog(onDismissRequest = onDone, containerColor = Raised, properties = secure,
            title = { Text(stringResource(R.string.unlock_next), color = Fg) },
            text = {
                Column {
                    Way(stringResource(R.string.unlock_biometric), stringResource(R.string.unlock_biometric_detail)) {
                        Unlock.keep(activity, d.id, title, s.password) { ok -> if (ok) { Unlock.setHow(activity, d.id, Unlock.BIOMETRIC); onDone() } }
                    }
                    Spacer(Modifier.height(10.dp))
                    Way(stringResource(R.string.unlock_type), null) { Unlock.setHow(activity, d.id, Unlock.TYPE); onDone() }
                }
            },
            confirmButton = {})
    }
}

@Composable
private fun Way(name: String, detail: String?, onClick: () -> Unit) {
    val shape = RoundedCornerShape(14.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(Surface).border(1.dp, Line, shape).clickable(onClick = onClick).padding(16.dp)) {
        Text(name, color = Fg, fontSize = 16.sp)
        if (detail != null) Text(detail, color = Muted, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(top = 4.dp))
    }
}

/** The password field: dots only, with no way to show, copy or cut what is in it. */
@Composable
private fun AskPassword(title: String, problem: Int?, secure: DialogProperties, onDone: () -> Unit, onPassword: (String) -> Unit) {
    // Not saveable: Android would write it to the app's saved state.
    val field = remember(problem) { TextFieldState() }
    DisposableEffect(field) { onDispose { field.clearText() } }
    fun go() { val p = field.text.toString(); field.clearText(); if (p.isNotEmpty()) onPassword(p) }
    AlertDialog(
        onDismissRequest = onDone,
        containerColor = Raised,
        properties = secure,
        title = { Text(title, color = Fg) },
        text = {
            val view = LocalView.current
            val focus = remember { FocusRequester() }
            LaunchedEffect(view) {
                // Not offered to a password manager to keep either.
                view.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
                delay(100); focus.requestFocus()
            }
            Column {
                if (problem != null) Text(stringResource(problem), color = Accent, fontSize = 14.sp, lineHeight = 19.sp, modifier = Modifier.padding(bottom = 10.dp))
                Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(16.dp)) {
                    BasicSecureTextField(
                        field, Modifier.fillMaxWidth().focusRequester(focus).describe(stringResource(R.string.unlock_hint)),
                        textStyle = TextStyle(color = Fg, fontSize = 18.sp), cursorBrush = SolidColor(Accent),
                        textObfuscationMode = TextObfuscationMode.Hidden,
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
                        onKeyboardAction = KeyboardActionHandler { go() },
                    )
                }
                Text(stringResource(R.string.unlock_hint), color = Muted, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(top = 10.dp))
            }
        },
        confirmButton = { TextButton(::go) { Text(stringResource(R.string.unlock), color = Accent) } },
        dismissButton = { TextButton(onDone) { Text(stringResource(R.string.cancel), color = Fg) } },
    )
}
