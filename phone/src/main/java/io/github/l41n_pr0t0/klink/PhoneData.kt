package io.github.l41n_pr0t0.klink

import android.Manifest.permission
import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.media.AudioManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.ContactsContract
import android.provider.Telephony
import android.telephony.SmsManager
import android.telephony.SubscriptionManager
import android.telephony.TelephonyManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * Phase 4 (ADR-044): SMS and contacts, calls, network signal. The core keeps the protocol; this
 * reads Android's providers for it. Messages: the core turns the computer's requests into
 * `sms-want-*` lines (`sms-forward`), answered with `sms-push`. Contacts: exported as vCards to a
 * folder the core reads (`contacts-dir`). Calls and signal: `call` and `signal` lines.
 */
object PhoneData {
    val PERMISSIONS = arrayOf(
        permission.READ_SMS, permission.SEND_SMS, permission.READ_CONTACTS,
        permission.READ_PHONE_STATE, permission.READ_CALL_LOG,
    )

    private var app: Context? = null
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private var calls: BroadcastReceiver? = null
    private var sms: ContentObserver? = null
    private var newestPushed = 0L
    private var lastSignal = emptyList<String>()
    private var callNumber: String? = null

    fun allowed(context: Context, p: String) = context.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    fun start(context: Context) {
        app = context.applicationContext
        main.post(::watch)
    }

    /** Starts what the permissions allow; called again when they are granted. */
    fun watch() {
        val c = app ?: return
        if (calls == null && allowed(c, permission.READ_PHONE_STATE)) {
            calls = object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) = onCall(context, intent)
            }.also { c.registerReceiver(it, IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED)) }
            main.post(signalLoop)
        }
        if (sms == null && allowed(c, permission.READ_SMS)) {
            newestPushed = System.currentTimeMillis()
            sms = object : ContentObserver(main) {
                override fun onChange(selfChange: Boolean) { io.execute(::pushNew) }
            }.also { c.contentResolver.registerContentObserver(Telephony.Sms.CONTENT_URI, true, it) }
        }
        if (allowed(c, permission.READ_CONTACTS)) io.execute(::exportContacts)
    }

    fun onLine(line: String) {
        val c = app ?: return
        val w = line.split(' ', limit = 3)
        when (w[0]) {
            // The core starts fresh with each link: give it this phone's settings again.
            "link-up" -> {
                Link.send("sms-forward")
                lastSignal = emptyList()
                if (allowed(c, permission.READ_CONTACTS)) io.execute(::exportContacts)
            }
            "sms-want-conversations" -> io.execute { push(w[1], conversations(c)) }
            "sms-want-thread" -> {
                val (thread, start, count) = w[2].split(' ').map { it.toLongOrNull() ?: -1 }
                io.execute { push(w[1], thread(c, thread, start, count)) }
            }
            "sms-want-send" -> io.execute { send(c, JSONObject(w[2])) }
            "mute-requested" -> c.getSystemService(AudioManager::class.java)
                .runCatching { adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_MUTE, 0) }
        }
    }

    fun stop() {
        val c = app ?: return
        calls?.let(c::unregisterReceiver); calls = null
        sms?.let(c.contentResolver::unregisterContentObserver); sms = null
        main.removeCallbacks(signalLoop)
    }

    // ---- messages ----------------------------------------------------------------------------

    private val COLUMNS = arrayOf(
        Telephony.Sms._ID, Telephony.Sms.THREAD_ID, Telephony.Sms.ADDRESS, Telephony.Sms.BODY,
        Telephony.Sms.DATE, Telephony.Sms.TYPE, Telephony.Sms.READ, Telephony.Sms.SUBSCRIPTION_ID,
    )

    // shortcut: SMS only; MMS (pictures, group chats) is not read yet: add the MMS provider when asked.
    private fun query(c: Context, where: String?, args: Array<String>?, limit: Long = -1): List<JSONObject> {
        // The computer asks on every connection; without the permission Android throws and the app dies.
        if (!allowed(c, permission.READ_SMS)) return emptyList()
        val order = Telephony.Sms.DATE + " DESC" + if (limit > 0) " LIMIT $limit" else ""
        return c.contentResolver.query(Telephony.Sms.CONTENT_URI, COLUMNS, where, args, order)?.use { cur ->
            buildList {
                while (cur.moveToNext()) add(
                    smsJson(cur.getLong(0), cur.getLong(1), cur.getString(2) ?: "", cur.getString(3) ?: "",
                        cur.getLong(4), cur.getInt(5), cur.getInt(6), cur.getInt(7)),
                )
            }
        } ?: emptyList()
    }

    /** The newest message of each thread. */
    private fun conversations(c: Context) = query(c, null, null).distinctBy { it.getLong("thread_id") }

    private fun thread(c: Context, id: Long, start: Long, count: Long) =
        if (start >= 0) query(c, "thread_id = ? AND date <= ?", arrayOf("$id", "$start"), count)
        else query(c, "thread_id = ?", arrayOf("$id"), count)

    private fun push(device: String, list: List<JSONObject>) {
        if (list.isNotEmpty()) Link.send("sms-push $device ${JSONArray(list)}")
    }

    /** New messages, in or out, to every computer that asked for messages. */
    private fun pushNew() {
        val c = app ?: return
        val new = query(c, "date > ?", arrayOf("$newestPushed"))
        if (new.isEmpty()) return
        newestPushed = new.maxOf { it.getLong("date") }
        push("*", new)
    }

    private fun send(c: Context, ask: JSONObject) {
        if (!allowed(c, permission.SEND_SMS)) return
        val sub = ask.optInt("sub", -1)
        @Suppress("DEPRECATION")
        val manager = if (sub >= 0) SmsManager.getSmsManagerForSubscriptionId(sub) else SmsManager.getDefault()
        val body = ask.optString("body")
        val to = ask.optJSONArray("to") ?: return
        // shortcut: a message to several people goes as one SMS each, not a group MMS.
        for (i in 0 until to.length()) {
            manager.sendMultipartTextMessage(to.getString(i), null, manager.divideMessage(body), null, null)
        }
    }

    // ---- contacts ----------------------------------------------------------------------------

    /** Every contact as `<lookup key>.vcf` in the app's files, dated by its last change. */
    private fun exportContacts() {
        val c = app ?: return
        val dir = File(c.filesDir, "contacts").apply { mkdirs() }
        val keep = mutableSetOf<String>()
        val cols = arrayOf(ContactsContract.Contacts.LOOKUP_KEY, ContactsContract.Contacts.CONTACT_LAST_UPDATED_TIMESTAMP)
        c.contentResolver.query(ContactsContract.Contacts.CONTENT_URI, cols, null, null, null)?.use { cur ->
            while (cur.moveToNext()) {
                val key = cur.getString(0) ?: continue
                val name = key.replace(Regex("[^A-Za-z0-9._-]"), "_").take(120) + ".vcf"
                keep += name
                val file = File(dir, name)
                val changed = cur.getLong(1)
                if (file.exists() && file.lastModified() == changed) continue
                val uri = Uri.withAppendedPath(ContactsContract.Contacts.CONTENT_VCARD_URI, key)
                runCatching {
                    c.contentResolver.openInputStream(uri)?.use { input -> file.outputStream().use(input::copyTo) }
                    file.setLastModified(changed)
                }
            }
        }
        dir.listFiles()?.filter { it.name !in keep }?.forEach { it.delete() }
        Link.send("contacts-dir ${dir.path}")
    }

    // ---- calls -------------------------------------------------------------------------------

    private fun onCall(c: Context, intent: Intent) {
        // Android sends this twice; only the second has the number (with READ_CALL_LOG).
        @Suppress("DEPRECATION")
        val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER)
        if (number != null) callNumber = number
        val state = when (intent.getStringExtra(TelephonyManager.EXTRA_STATE)) {
            TelephonyManager.EXTRA_STATE_RINGING -> "ringing"
            TelephonyManager.EXTRA_STATE_OFFHOOK -> "talking"
            else -> "idle"
        }
        if (state == "ringing" && number == null) return
        val n = callNumber
        io.execute { Link.send(callLine(state, n, n?.let { contactName(c, it) })) }
        if (state == "idle") callNumber = null
    }

    private fun contactName(c: Context, number: String): String? {
        if (!allowed(c, permission.READ_CONTACTS)) return null
        val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number))
        return runCatching {
            c.contentResolver.query(uri, arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME), null, null, null)
                ?.use { if (it.moveToFirst()) it.getString(0) else null }
        }.getOrNull()
    }

    // ---- signal ------------------------------------------------------------------------------

    private val signalLoop = object : Runnable {
        override fun run() {
            io.execute(::reportSignal)
            main.postDelayed(this, 20_000)
        }
    }

    @SuppressLint("MissingPermission")
    private fun reportSignal() {
        val c = app ?: return
        if (!allowed(c, permission.READ_PHONE_STATE)) return
        val subs = runCatching { c.getSystemService(SubscriptionManager::class.java).activeSubscriptionInfoList }.getOrNull().orEmpty()
        val tm = c.getSystemService(TelephonyManager::class.java)
        val lines = subs.map { s ->
            val t = tm.createForSubscriptionId(s.subscriptionId)
            val level = runCatching { t.signalStrength?.level }.getOrNull()
            val type = runCatching { t.dataNetworkType }.getOrDefault(0)
            signalLine(s.subscriptionId, if (level == null) null else networkName(type), level ?: 0, s.carrierName?.toString())
        }
        if (lines != lastSignal) { lastSignal = lines; lines.forEach(Link::send) }
    }

    @Composable
    fun Tiles(d: Device) {
        val context = LocalContext.current
        var missing by remember { mutableStateOf(PERMISSIONS.any { !allowed(context, it) }) }
        val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            missing = PERMISSIONS.any { p -> !allowed(context, p) }
            watch()
        }
        if (!missing) return
        Row(
            Modifier.fillMaxWidth().clickable { ask.launch(PERMISSIONS) }.padding(horizontal = 24.dp, vertical = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Messages and calls", color = White, fontSize = 16.sp, modifier = Modifier.weight(1f))
            Text("Allow", color = Pink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

/** One SMS as the core's `sms-push` reads it (`Message.toJsonObject`). */
fun smsJson(id: Long, thread: Long, address: String, body: String, date: Long, type: Int, read: Int, sub: Int): JSONObject =
    JSONObject()
        .put("addresses", JSONArray().put(JSONObject().put("address", address)))
        .put("body", body).put("date", date).put("type", type).put("read", read)
        .put("thread_id", thread).put("_id", id).put("sub_id", sub).put("event", 1)

fun callLine(state: String, number: String?, name: String?) =
    listOfNotNull("call", state, number?.takeIf { it.isNotBlank() } ?: "-", name?.takeIf { it.isNotBlank() }).joinToString(" ")

/** `signal`; a null [type] means no service. */
fun signalLine(sub: Int, type: String?, level: Int, carrier: String?) =
    if (type == null) "signal $sub off" else listOfNotNull("signal $sub $type $level", carrier?.takeIf { it.isNotBlank() }).joinToString(" ")

/** `TelephonyManager.NETWORK_TYPE_*` as the computer names them (`ASUUtils.networkTypeToString`). */
fun networkName(type: Int) = when (type) {
    20 -> "5G"; 13 -> "LTE"; 4, 17 -> "CDMA"; 2 -> "EDGE"; 1 -> "GPRS"; 16 -> "GSM"
    8, 9, 10, 15 -> "HSPA"; 3 -> "UMTS"; 5, 6, 7, 12, 14 -> "CDMA2000"; 11 -> "iDEN"; else -> "Unknown"
}
