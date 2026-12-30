package dev.ksnexus.rugenhost

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import java.io.File

/** Keeps the server and its tunnel running while its notification is shown. */
class HostService : Service() {
    private var session: HostSession? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private val onStatus: (HostStatus) -> Unit = ::statusChanged

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            session?.requestStop() ?: stopSelf()
            return START_NOT_STICKY
        }
        showForeground()
        if (session == null) startSession(intent)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        session?.requestStop()
        HostState.unobserve(onStatus)
        wakeLock?.release()
        wifiLock?.release()
        super.onDestroy()
    }

    private fun startSession(intent: Intent?) {
        DataTasks.data(this).recover()
        val data = DataTasks.dataDir(this).apply { mkdirs() }
        val libraries = applicationInfo.nativeLibraryDir
        HostState.publish(HostStatus(Phase.STARTING))
        session = HostSession(
            serverBinary = File(libraries, "librugen_server.so"),
            tunnelBinary = File(libraries, "libcloudflared.so"),
            dataDir = data,
            tempDir = cacheDir,
            name = intent?.getStringExtra(EXTRA_NAME).orEmpty(),
            motd = intent?.getStringExtra(EXTRA_MOTD).orEmpty(),
            color = intent?.getStringExtra(EXTRA_COLOR).orEmpty(),
            fightRules = intent?.getStringExtra(EXTRA_RULES).orEmpty(),
            rankedLife = intent?.getIntExtra(EXTRA_LIFE, FightRules.LIFE) ?: FightRules.LIFE,
            log = HostState::log,
            publish = HostState::publish,
        ).also { it.start() }
        holdLocks()
        // after the STARTING above, so an old STOPPED does not end this run
        mainExecutor.execute { HostState.observe(onStatus) }
    }

    private fun statusChanged(status: HostStatus) {
        if (status.phase == Phase.STOPPED || status.phase == Phase.FAILED) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        } else {
            getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification(status))
        }
    }

    @Suppress("DEPRECATION") // still the mode that keeps Wi-Fi awake with the screen off
    private fun holdLocks() {
        wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "rugenhost:server")
            .apply { acquire() }
        wifiLock = getSystemService(WifiManager::class.java)
            .createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "rugenhost:server")
            .apply { acquire() }
    }

    private fun showForeground() {
        val channel = NotificationChannel(CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val shown = notification(HostState.status)
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIFICATION, shown, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(NOTIFICATION, shown)
        }
    }

    private fun notification(status: HostStatus): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, HostService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(Strike.CARMINE)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(statusText(this, status))
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build())
            .build()
    }

    companion object {
        private const val CHANNEL = "server"
        private const val NOTIFICATION = 1
        private const val ACTION_STOP = "dev.ksnexus.rugenhost.STOP"
        private const val EXTRA_NAME = "name"
        private const val EXTRA_MOTD = "motd"
        private const val EXTRA_COLOR = "color"
        private const val EXTRA_RULES = "rules"
        private const val EXTRA_LIFE = "ranked_life"

        fun start(context: Context, name: String, motd: String, color: String, rules: FightRules) {
            context.startForegroundService(
                Intent(context, HostService::class.java)
                    .putExtra(EXTRA_NAME, name)
                    .putExtra(EXTRA_MOTD, motd)
                    .putExtra(EXTRA_COLOR, color)
                    .putExtra(EXTRA_RULES, rules.names)
                    .putExtra(EXTRA_LIFE, rules.rankedLife),
            )
        }

        fun stop(context: Context) {
            context.startService(Intent(context, HostService::class.java).setAction(ACTION_STOP))
        }
    }
}

fun statusText(context: Context, status: HostStatus): String = when (status.phase) {
    Phase.STOPPED -> context.getString(R.string.status_stopped)
    Phase.STARTING -> context.getString(R.string.status_starting)
    Phase.CONNECTING -> context.getString(R.string.status_connecting)
    Phase.ONLINE -> context.getString(R.string.status_online)
    Phase.RECONNECTING -> context.getString(R.string.status_reconnecting)
    Phase.STOPPING -> context.getString(R.string.stopping)
    Phase.FAILED -> context.getString(R.string.status_failed, status.error.orEmpty())
}
