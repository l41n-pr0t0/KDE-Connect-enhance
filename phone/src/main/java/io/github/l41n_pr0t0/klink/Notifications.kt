package io.github.l41n_pr0t0.klink

import android.app.Notification
import android.app.RemoteInput
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import java.util.concurrent.ConcurrentHashMap

/**
 * Sends this phone's notifications to the computers (`notify`, `notify-cancel`) and carries
 * out the actions and replies the computers send back. Runs once the user allows KLINK
 * notification access.
 */
class Notifications : NotificationListenerService() {
    override fun onListenerConnected() {
        current = this
        activeNotifications?.forEach(::post)
    }

    override fun onListenerDisconnected() { current = null }

    override fun onNotificationPosted(sbn: StatusBarNotification) = post(sbn)

    override fun onNotificationRemoved(sbn: StatusBarNotification) {
        sentLines.remove(wireKey(sbn.key))
        if (shown.remove(wireKey(sbn.key)) != null) Link.send("notify-cancel ${wireKey(sbn.key)}")
    }

    private fun post(sbn: StatusBarNotification) {
        val n = sbn.notification
        if (sbn.packageName == packageName || sbn.isOngoing || n.flags and Notification.FLAG_GROUP_SUMMARY != 0) return
        val extras = n.extras
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val text = (extras.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: extras.getCharSequence(Notification.EXTRA_TEXT))?.toString().orEmpty()
        if (title.isEmpty() && text.isEmpty()) return
        val app = try {
            packageManager.getApplicationLabel(packageManager.getApplicationInfo(sbn.packageName, 0)).toString()
        } catch (_: Exception) { sbn.packageName }
        val actions = n.actions.orEmpty().filter { it.remoteInputs.isNullOrEmpty() }.map { field(it.title.toString()).replace(",", " ") }
        val canReply = n.actions.orEmpty().any { !it.remoteInputs.isNullOrEmpty() }
        shown[wireKey(sbn.key)] = sbn
        val line = notifyLine(wireKey(sbn.key), app, title, text, actions, canReply)
        // Apps repost a notification unchanged (Messages does for each SMS): send it once.
        if (sentLines.put(wireKey(sbn.key), line) == line) return
        Link.send(line)
    }

    /** An action button the computer pressed, by its title. */
    fun action(key: String, title: String) {
        val a = shown[key]?.notification?.actions?.firstOrNull { field(it.title.toString()).replace(",", " ") == title } ?: return
        try { a.actionIntent.send() } catch (_: Exception) {}
    }

    /** A reply typed on the computer, through the notification's reply action. */
    fun reply(key: String, message: String) {
        val a = shown[key]?.notification?.actions?.firstOrNull { !it.remoteInputs.isNullOrEmpty() } ?: return
        val intent = Intent()
        val results = Bundle().apply { a.remoteInputs.forEach { putCharSequence(it.resultKey, message) } }
        RemoteInput.addResultsToIntent(a.remoteInputs, intent, results)
        try { a.actionIntent.send(this, 0, intent) } catch (_: Exception) {}
    }

    companion object {
        @Volatile var current: Notifications? = null
        private val shown = ConcurrentHashMap<String, StatusBarNotification>()
        private val sentLines = ConcurrentHashMap<String, String>()

        fun allowed(c: Context): Boolean =
            Settings.Secure.getString(c.contentResolver, "enabled_notification_listeners").orEmpty()
                .contains(ComponentName(c, Notifications::class.java).flattenToString())

        fun askIntent() = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
    }
}

/** One `notify` command line: the core splits it on " | " and reads one line. */
fun notifyLine(key: String, app: String, title: String, text: String, actions: List<String>, canReply: Boolean): String {
    // Empty fields would end the line in " | ", which a trimmed line loses.
    val a = field(app).ifEmpty { "?" }
    val t = field(title).ifEmpty { a }
    val parts = mutableListOf(a, t, field(text).ifEmpty { t })
    if (actions.isNotEmpty()) parts += actions.joinToString(",")
    if (canReply) parts += "reply"
    return "notify $key " + parts.joinToString(" | ")
}

/** A notification key as one word: the core reads the key up to the first space. */
fun wireKey(key: String) = key.replace(' ', '_')

/** A field of a `notify` line: one line, and no " | " inside it. */
fun field(s: String) = s.replace(Regex("\\s+"), " ").replace(" | ", " / ").trim()
