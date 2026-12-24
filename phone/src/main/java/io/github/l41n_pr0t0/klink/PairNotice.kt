package io.github.l41n_pr0t0.klink

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.SystemClock

/**
 * Pairing requests from other devices while Knit is not on screen: a notification with the key,
 * Accept and Reject. The one still open is kept, so that Knit shows it when opened.
 */
object PairNotice {
    private const val CHANNEL = "pairing"
    private const val NOTIFY_PAIR = 5
    /** The core gives up on an unanswered request after this long (INCOMING_TIMEOUT_SECS). */
    private const val TIMEOUT_MS = 25_000L

    @Volatile private var last: Pair<Event.PairRequest, Long>? = null

    /** The request that still waits for an answer. */
    val waiting: Event.PairRequest?
        get() = last?.takeIf { SystemClock.elapsedRealtime() - it.second < TIMEOUT_MS }?.first

    fun createChannel(c: Context) = manager(c).createNotificationChannel(
        NotificationChannel(CHANNEL, c.localized().getString(R.string.channel_pairing), NotificationManager.IMPORTANCE_HIGH),
    )

    /** Accepted, rejected here or there, or timed out: each ends the request in one of these lines. */
    fun on(c: Context, e: Event) {
        when (e) {
            is Event.PairRequest -> {
                last = e to SystemClock.elapsedRealtime()
                if (!MainActivity.onScreen) show(c, e)
            }
            is Event.PairFailed -> done(c, e.id)
            is Event.Other -> {
                val w = e.line.split(' ')
                if (w[0] == "paired" || w[0] == "unpaired") done(c, w.getOrElse(1) { "" })
            }
            else -> {}
        }
    }

    private fun done(c: Context, id: String) {
        if (last?.first?.id == id) last = null
        manager(c).cancel(id, NOTIFY_PAIR)
    }

    private fun show(c: Context, r: Event.PairRequest) {
        val words = c.localized()
        // Grouped like on the pairing screen.
        val key = r.key.chunked(3).joinToString(" ")
        val open = PendingIntent.getActivity(
            c, NOTIFY_PAIR, Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        fun answer(command: String, label: Int): Notification.Action.Builder {
            val intent = Intent(c, PairAnswerReceiver::class.java).setAction(command).putExtra("id", r.id)
            val send = PendingIntent.getBroadcast(c, r.id.hashCode(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            return Notification.Action.Builder(null, words.getString(label), send)
        }
        val accept = answer(ACCEPT, R.string.accept)
        if (Build.VERSION.SDK_INT >= 31) accept.setAuthenticationRequired(true)
        manager(c).notify(
            r.id, NOTIFY_PAIR,
            Notification.Builder(c, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(words.getString(R.string.wants_to_pair, r.name))
                .setContentText(key)
                .setStyle(Notification.BigTextStyle().bigText("$key\n${words.getString(R.string.compare_key)}"))
                // Its own group: not bundled with "Received" notifications.
                .setGroup(CHANNEL)
                .setContentIntent(open)
                .setTimeoutAfter(TIMEOUT_MS)
                .addAction(answer(REJECT, R.string.reject).build())
                .addAction(accept.build())
                .build(),
        )
    }

    private fun manager(c: Context) = c.getSystemService(NotificationManager::class.java)

    const val ACCEPT = "accept"
    const val REJECT = "reject"
}

/** Accept and Reject on the notification. The core's answer takes the notification away. */
class PairAnswerReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val id = i.getStringExtra("id") ?: return
        when (i.action) {
            // Before Android 12 a button also works on the lock screen: not for letting a device in.
            PairNotice.ACCEPT -> if (!c.getSystemService(KeyguardManager::class.java).isDeviceLocked) Link.send("accept $id")
            PairNotice.REJECT -> Link.send("reject $id")
        }
    }
}
