package io.github.l41n_pr0t0.klink

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.os.IBinder
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Keeps the core running while the app is in the background. */
class KlinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var multicast: WifiManager.MulticastLock? = null

    override fun onCreate() {
        super.onCreate()
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL_RUNNING, "Running", NotificationManager.IMPORTANCE_MIN))
        nm.createNotificationChannel(NotificationChannel(CHANNEL_PING, "Ping", NotificationManager.IMPORTANCE_HIGH))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val running = Notification.Builder(this, CHANNEL_RUNNING)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("KLINK")
            .setContentIntent(open)
            .build()
        startForeground(1, running, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)

        // Discovery answers broadcasts and mDNS, which Wi-Fi drops without this lock.
        multicast = getSystemService(WifiManager::class.java).createMulticastLock("klink").apply {
            setReferenceCounted(false)
            acquire()
        }

        val config = File(filesDir, "klink").apply { mkdirs() }
        val me = File(config, "device.json")
        if (!me.exists()) {
            me.writeText(JSONObject(mapOf("device_id" to "", "device_name" to Build.MODEL, "device_type" to "phone")).toString())
        }
        val downloads = getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: filesDir
        Core.start(config.path, controlPath(), downloads.path)
        Link.connect(scope, controlPath())
        scope.launch {
            Link.events.collect { line ->
                val e = parseEvent(line)
                if (e is Event.Ping) {
                    nm.notify(
                        e.id.hashCode(),
                        Notification.Builder(this@KlinkService, CHANNEL_PING)
                            .setSmallIcon(R.drawable.ic_notification)
                            .setContentTitle(e.message.ifEmpty { "Ping" })
                            .setContentIntent(open)
                            .setAutoCancel(true)
                            .build(),
                    )
                }
            }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int) = START_STICKY

    override fun onDestroy() {
        multicast?.release()
        scope.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun controlPath() = File(filesDir, "control.sock").path

    companion object {
        const val CHANNEL_RUNNING = "running"
        const val CHANNEL_PING = "ping"
    }
}
