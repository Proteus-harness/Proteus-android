package dev.proteus.remote

import android.app.*
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder

class DesktopLinkService : Service() {
    private val link get() = (application as ProteusApplication).link
    private val manager get() = getSystemService(NotificationManager::class.java)
    private var shown: String? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        manager.createNotificationChannels(listOf(
            NotificationChannel(LINK, "Фоновая связь", NotificationManager.IMPORTANCE_LOW),
            NotificationChannel(ALERTS, "События чата", NotificationManager.IMPORTANCE_DEFAULT),
        ))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            link.setEnabled(false)
            stopSelf(startId)
        } else {
            try {
                startForeground(STATUS, connection("Подключение к ПК…"), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
                shown = null
                if (!link.attach(this)) stopSelf(startId)
            } catch (_: RuntimeException) {
                link.failed()
                stopSelf(startId)
            }
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        link.detach(this)
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    private fun notification(channel: String, description: String) = Notification.Builder(this, channel)
        .setSmallIcon(R.drawable.ic_chat).setContentTitle("Proteus").setContentText(description)
        .setVisibility(Notification.VISIBILITY_SECRET)
        .setContentIntent(PendingIntent.getActivity(this, 0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE))

    private fun connection(description: String) = notification(LINK, description)
        .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false)
        .addAction(Notification.Action.Builder(null, "Остановить фоновую связь", PendingIntent.getService(
            this, 1, Intent(this, DesktopLinkService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE,
        )).build()).build()

    internal fun display(status: BackgroundStatus, alert: String?) {
        if (!manager.areNotificationsEnabled()) return
        if (shown != status.description) {
            shown = status.description
            manager.notify(STATUS, connection(status.description))
        }
        if (alert != null) manager.notify(EVENT, notification(ALERTS, alert).setAutoCancel(true).build())
    }

    internal companion object {
        const val EVENT = 102
        private const val STATUS = 101
        private const val STOP = "dev.proteus.remote.stop_background"
        private const val LINK = "link"
        private const val ALERTS = "chat"
    }
}
