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
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Keeps the core running while the app is in the background. */
class KlinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var multicast: WifiManager.MulticastLock? = null
    private var everyday: Everyday? = null

    override fun onCreate() {
        super.onCreate()
        Opt.load(this)
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL_RUNNING, localized().getString(R.string.channel_running), NotificationManager.IMPORTANCE_MIN))
        nm.createNotificationChannel(NotificationChannel(CHANNEL_PING, localized().getString(R.string.channel_ping), NotificationManager.IMPORTANCE_HIGH))
        PairNotice.createChannel(this)
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val running = Notification.Builder(this, CHANNEL_RUNNING)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("Knit")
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
        Send.clearCache(this)
        val everyday = Everyday(this, downloads).also { Everyday.current = it; it.start() }
        this.everyday = everyday
        for (phase in phases) phase(this)
        Core.start(config.path, controlPath(), downloads.path)
        Link.connect(scope, controlPath())
        scope.launch { delay(1500); Addresses.connectAll(this@KlinkService) }
        scope.launch {
            val listing = mutableListOf<Device>()
            Link.events.collect { line ->
                val e = parseEvent(line)
                everyday.on(e)
                Clips.onEvent(e)
                PairNotice.on(this@KlinkService, e)
                Control.onLine(line); PhoneData.onLine(line); MediaScreen.onLine(line); Features.onLine(line); Board.onLine(line); Sync.onLine(line); Photos.onLine(line); Unlock.onLine(this@KlinkService, line)
                when (e) {
                    is Event.DeviceLine -> listing += e.device
                    Event.End -> {
                        Send.paired = listing.filter { it.paired }
                        Send.paired.forEach { Link.send("clip-prefs ${it.id}") }
                        listing.clear()
                    }
                    is Event.NotificationAction -> Notifications.current?.action(e.key, e.action)
                    is Event.NotificationReply -> Notifications.current?.reply(e.key, e.message)
                    else -> {}
                }
                val word = line.substringBefore(' ')
                if (word in setOf("link-up", "paired", "unpaired", "connected", "disconnected")) Link.send("devices")
                if (word in setOf("connected", "paired")) everyday.resendBattery()
                if (e is Event.Ping) {
                    nm.notify(
                        e.id.hashCode(),
                        Notification.Builder(this@KlinkService, CHANNEL_PING)
                            .setSmallIcon(R.drawable.ic_notification)
                            .setContentTitle(e.message.ifEmpty { localized().getString(R.string.channel_ping) })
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
        everyday?.stop()
        Control.stop(); PhoneData.stop(); MediaScreen.stop(); Photos.stop()
        Everyday.current = null
        multicast?.release()
        scope.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun controlPath() = File(filesDir, "control.sock").path

    /** Phases 3–5 (ADR-044), each in its own file. */
    private val phases = listOf<(android.content.Context) -> Unit>(Control::start, PhoneData::start, MediaScreen::start, Photos::start)

    companion object {
        const val CHANNEL_RUNNING = "running"
        const val CHANNEL_PING = "ping"
    }
}
