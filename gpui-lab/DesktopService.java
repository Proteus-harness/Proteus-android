package dev.proteus.gpuilab;

import android.Manifest;
import android.app.KeyguardManager;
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
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.SystemClock;

/** Raises the priority of the process owning the native Desktop link. No
 * second transport or polling. Only explicit cancellation does blocking I/O,
 * off the main looper. SystemUI ticks the chronometer, not this process. */
public final class DesktopService extends Service {
    private static final String CHANNEL = "desktop_link";
    // Notification.EXTRA_REQUEST_PROMOTED_ONGOING (36.1). We compile against 36.0.
    private static final String EXTRA_REQUEST_PROMOTED_ONGOING = "android.requestPromotedOngoing";
    private static final String STOP = "dev.proteus.gpuilab.STOP_BACKGROUND";
    private static final String CANCEL = "dev.proteus.gpuilab.CANCEL_RUN.";
    private static final int ID = 2;
    private static DesktopService current;
    private final Handler main = new Handler(Looper.getMainLooper());
    private long lastPosted;
    private final Runnable repaint = this::publish;
    private static final DesktopSession session = new DesktopSession();
    // Channel changes need not kill the process or resume the Activity.
    private final BroadcastReceiver notificationSettings = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            if (!allowed(context)) enable(context, false);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        current = this;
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
        refresh();
        if (session.enabled) enable(app, true);
    }

    static void watching(long visit) {
        session.watching(visit);
        refresh();
    }

    static void progress(long owner, long ticket, int phase, int tools, int queued,
                         int context, long output) {
        if (session.update(owner, ticket, phase, tools, queued, context, output,
                SystemClock.elapsedRealtime())) refresh();
    }

    // Coalesce bursts from the reader into the latest state. Never enqueue a
    // periodic tick, and do not resurrect a stopped or disconnected service.
    private static void refresh() {
        if (current == null || !session.started || !session.wanted()) return;
        if (!current.main.hasCallbacks(current.repaint)) {
            current.main.postAtTime(current.repaint, current.lastPosted + 1000);
        }
    }

    private void publish() {
        if (current != this || !session.started || !session.wanted()) return;
        lastPosted = SystemClock.uptimeMillis();
        try {
            getSystemService(NotificationManager.class).notify(ID, notification());
        } catch (SecurityException ignored) {
            enable(this, false);
        }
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
        String action = intent == null ? null : intent.getAction();
        if (action != null && action.startsWith(CANCEL)) {
            // A delivered PendingIntent can outlive the Activity or even the
            // process. It must neither start a new connection nor target a successor.
            if (session.wanted() && session.started) {
                long ticket = session.ticket();
                if (action.equals(CANCEL + ticket) && !getSystemService(KeyguardManager.class).isDeviceLocked()
                        && session.requestCancel(ticket)) {
                    refresh();
                    new Thread(() -> {
                        if (!LabActivity.cancelRun(ticket)) {
                            main.post(() -> {
                                if (session.cancelFailed(ticket)) refresh();
                            });
                        }
                    }, "proteus-stop").start();
                }
                return START_NOT_STICKY;
            }
        } else if (STOP.equals(action)) {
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
                lastPosted = SystemClock.uptimeMillis();
                return START_NOT_STICKY;
            } catch (SecurityException | IllegalStateException ignored) {
                enable(this, false);
            }
        }
        stopSelf(startId);
        return START_NOT_STICKY;
    }

    private boolean canPromote() {
        if (Build.VERSION.SDK_INT < 36) return false;
        try {
            return getSystemService(NotificationManager.class).canPostPromotedNotifications();
        } catch (SecurityException | IllegalStateException ignored) {
            // A failed promotion check must not disable the ordinary foreground service.
            return false;
        }
    }

    private Notification notification() {
        PendingIntent open = LabActivity.openChat(this);
        PendingIntent stop = PendingIntent.getService(this, ID,
                new Intent(this, DesktopService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        long ticket = session.ticket();
        String detail = session.detail();
        Notification.Builder builder = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_notify_sync_noanim)
                .setContentTitle(session.title())
                .setContentText(detail)
                .setStyle(new Notification.BigTextStyle().bigText(detail))
                .setContentIntent(open)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setCategory(ticket != 0 ? Notification.CATEGORY_PROGRESS : Notification.CATEGORY_SERVICE)
                .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(ticket != 0);
        if (ticket != 0) {
            // SystemUI ticks the shade and status chip. Leave short text unset so it
            // doesn't replace the timer. Never promote an idle link or standalone prompt.
            builder.setWhen(System.currentTimeMillis() - session.age(SystemClock.elapsedRealtime()))
                    .setUsesChronometer(true).setChronometerCountDown(false);
            if (canPromote()) {
                builder.getExtras().putBoolean(EXTRA_REQUEST_PROMOTED_ONGOING, true);
            }
            builder.addAction(new Notification.Action.Builder(null, "Открыть", open).build());
        }
        if (session.canCancel()) {
            // The Intent action participates in PendingIntent identity; extras do not.
            PendingIntent cancel = PendingIntent.getService(this, ID,
                    new Intent(this, DesktopService.class).setAction(CANCEL + ticket),
                    PendingIntent.FLAG_IMMUTABLE);
            Notification.Action.Builder button = new Notification.Action.Builder(null, "Стоп", cancel);
            if (Build.VERSION.SDK_INT >= 31) button.setAuthenticationRequired(true);
            builder.addAction(button.build());
        }
        builder.addAction(new Notification.Action.Builder(null, "Отключить фон", stop).build());
        if (Build.VERSION.SDK_INT >= 31) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        }
        return builder.build();
    }

    @Override public void onDestroy() {
        current = null;
        main.removeCallbacks(repaint);
        unregisterReceiver(notificationSettings);
        session.started = false;
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
}
