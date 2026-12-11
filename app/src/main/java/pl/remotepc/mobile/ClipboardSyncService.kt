package pl.remotepc.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import java.util.concurrent.Executors

/** Receives clipboard text from the paired PC. */
class ClipboardSyncService : Service() {
    private val timer = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private lateinit var peer: ClipboardPeer
    @Volatile private var connection: LanWire? = null
    @Volatile private var ended = false
    private var identity = ""
    private var previous: String? = null
    private var started = false
    private var busy = false
    private var initialized = false
    private var failures = 0

    private val tick = object : Runnable {
        override fun run() {
            if (ended) return
            if (!peer.background()) {
                stopSelf()
                return
            }
            if (screenOn()) check()
            timer.postDelayed(this, if (failures == 0) 2800 else 6500)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        peer = ClipboardPeer(this)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            peer.settings.edit().putBoolean(ClipboardPeer.BACKGROUND, false).apply()
            stopSelf()
            return START_NOT_STICKY
        }
        if (!started) {
            val notification = foregroundNotification()
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTICE, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
            } else {
                startForeground(NOTICE, notification)
            }
            started = true
        }
        timer.removeCallbacks(tick)
        timer.post(tick)
        return START_NOT_STICKY
    }

    private fun foregroundNotification(): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel("clipboard", "Schowek RemotePC", NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 0, Intent(this, ClipboardSyncService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        val send = PendingIntent.getActivity(
            this, 75, Intent(this, SendCopiedTextActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, "clipboard")
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle("RemotePC · schowek w tle")
            .setContentText("Odbieranie tekstu ze sparowanego komputera")
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, "Wyślij schowek na PC", send).build())
            .addAction(Notification.Action.Builder(null, "Zatrzymaj", stop).build())
            .build()
    }

    private fun check() {
        if (busy) return
        val token = peer.token()
        val last = previous
        val changed = identity != token
        val rediscover = failures > 0 && failures % 3 == 0
        busy = true
        worker.execute {
            var received: String? = null
            var success = false
            try {
                if (ended || !peer.background()) return@execute
                if (changed) disconnect()
                val wire = connection ?: peer.connect(rediscover).also { connection = it }
                if (ended || !peer.background()) return@execute
                val result = peer.exchange(wire, token, "clipWatch", "previous", if (changed) null else last)
                if (result.has("text")) received = result.getString("text")
                success = true
            } catch (_: Exception) {
                disconnect()
            } finally {
                if (ended) disconnect()
                timer.post { complete(token, received, success) }
            }
        }
    }

    private fun complete(token: String, value: String?, success: Boolean) {
        busy = false
        if (ended || !peer.background() || token != peer.token()) return
        failures = if (success) 0 else failures + 1
        if (!success) return
        if (identity != token) {
            identity = token
            initialized = false
            previous = null
        }
        if (value == null) return
        if (initialized && value != previous && !MainActivity.ownsClipboardFocus() && screenOn()) {
            try {
                getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("RemotePC", value))
                lastReceived = value
            } catch (_: SecurityException) {
                // Some Android configurations restrict background clipboard access.
            }
        }
        previous = value
        initialized = true
    }

    private fun disconnect() {
        val wire = connection
        connection = null
        wire?.close()
    }

    private fun screenOn() = getSystemService(PowerManager::class.java).isInteractive

    override fun onDestroy() {
        ended = true
        lastReceived = null
        timer.removeCallbacksAndMessages(null)
        disconnect()
        worker.shutdownNow()
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    companion object {
        private const val STOP = "pl.remotepc.mobile.STOP_CLIPBOARD"
        private const val NOTICE = 87

        @JvmField
        var lastReceived: String? = null
    }
}
