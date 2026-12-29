package dev.proteus.gpuilab;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.IntentFilter;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;

/** Raises the priority of the process owning the native Desktop link. No
 * socket, worker, timer or Activity reference here. All events run on main. */
public final class DesktopService extends Service {
    private static final String CHANNEL = "desktop_link";
    private static final String STOP = "dev.proteus.gpuilab.STOP_BACKGROUND";
    private static final int ID = 2;
    private static final DesktopSession session = new DesktopSession();
    // Channel changes need not kill the process or resume the Activity.
    private final BroadcastReceiver notificationSettings = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            if (!allowed(context)) enable(context, false);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        IntentFilter filter = new IntentFilter(NotificationManager.ACTION_APP_BLOCK_STATE_CHANGED);
        filter.addAction(NotificationManager.ACTION_NOTIFICATION_CHANNEL_BLOCK_STATE_CHANGED);
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(notificationSettings, filter, RECEIVER_NOT_EXPORTED);
        } else {
            registerReceiver(notificationSettings, filter);
        }
    }

    private static SharedPreferences preferences(Context app) {
        return app.getSharedPreferences("notifications", MODE_PRIVATE);
    }

    static void visible(Context app, boolean visible) {
        session.visible = visible;
        if (visible) {
            enable(app, preferences(app).getBoolean(CHANNEL, false));
        }
    }

    static void connected(Context app, long visit) {
        session.connected(visit);
        if (session.enabled) enable(app, true);
    }

    static void watching(long visit) {
        session.watching(visit);
    }

    static void lost(Context app, long visit) {
        if (session.lost(visit)) stop(app);
    }

    static void enable(Context app, boolean enabled) {
        session.enabled = enabled && allowed(app);
        if (session.canStart()) {
            try {
                session.started = app.startForegroundService(new Intent(app, DesktopService.class)) != null;
            } catch (SecurityException | IllegalStateException ignored) {
                // Visibility can change between the lifecycle check and IPC.
                session.started = false;
            }
            if (!session.started) session.enabled = false;
        }
        if (!session.wanted()) stop(app);
        if (preferences(app).getBoolean(CHANNEL, false) != session.enabled) {
            preferences(app).edit().putBoolean(CHANNEL, session.enabled).apply();
        }
        LabActivity.backgroundChanged(session.enabled);
    }

    private static boolean allowed(Context app) {
        if (Build.VERSION.SDK_INT >= 33 && app.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) return false;
        NotificationManager manager = app.getSystemService(NotificationManager.class);
        if (manager == null || !manager.areNotificationsEnabled()) return false;
        NotificationChannel channel = manager.getNotificationChannel(CHANNEL);
        if (channel == null) {
            channel = new NotificationChannel(CHANNEL, "Связь с компьютером", NotificationManager.IMPORTANCE_LOW);
            channel.setSound(null, null);
            channel.enableVibration(false);
            channel.setShowBadge(false);
            manager.createNotificationChannel(channel);
            channel = manager.getNotificationChannel(CHANNEL);
        }
        return channel != null && channel.getImportance() != NotificationManager.IMPORTANCE_NONE;
    }

    private static void stop(Context app) {
        if (session.started) app.stopService(new Intent(app, DesktopService.class));
        session.started = false;
    }

    @Override public IBinder onBind(Intent intent) { return null; }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && STOP.equals(intent.getAction())) {
            // A stale PendingIntent must not require the native library in a
            // fresh process that never created an Activity.
            if (session.enabled) enable(this, false);
            else preferences(this).edit().putBoolean(CHANNEL, false).apply();
        } else if (session.wanted()) {
            try {
                if (!allowed(this)) {
                    enable(this, false);
                    stopSelf(startId);
                    return START_NOT_STICKY;
                }
                session.started = true;
                startForeground(ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
                return START_NOT_STICKY;
            } catch (SecurityException | IllegalStateException ignored) {
                enable(this, false);
            }
        }
        stopSelf(startId);
        return START_NOT_STICKY;
    }

    private Notification notification() {
        PendingIntent stop = PendingIntent.getService(this, ID,
                new Intent(this, DesktopService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder builder = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_notify_sync_noanim)
                .setContentTitle("Связь с компьютером")
                .setContentText("Proteus поддерживает соединение в фоне")
                .setContentIntent(LabActivity.openChat(this))
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setCategory(Notification.CATEGORY_SERVICE)
                .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false)
                .addAction(new Notification.Action.Builder(null, "Отключить фон", stop).build());
        if (Build.VERSION.SDK_INT >= 31) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        }
        return builder.build();
    }

    @Override public void onDestroy() {
        unregisterReceiver(notificationSettings);
        session.started = false;
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
}
