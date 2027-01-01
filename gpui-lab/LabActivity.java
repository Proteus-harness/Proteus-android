package dev.proteus.gpuilab;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Rect;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import java.util.List;
import dev.gpui.mobile.GpuiInputActivity;

/** Android owns the input connection and the replaceable Surface. The GPUI
 * app, its dispatcher and the chat live on a single process-lifetime thread. */
public final class LabActivity extends GpuiInputActivity implements SurfaceHolder.Callback {
    private native void attach(Context application);
    private static native void surface(Surface surface, float density);
    private static native void active(boolean resumed, boolean animations);
    private static native boolean touch(int action, int id, float x, float y);
    private static native void hardwareKey(int code, int action, int modifiers);
    private static native boolean back();
    private static native void systemBars(int top, int right, int bottom, int left);
    private static native void imeHeight(int pixels);

    private static final String COMPLETION_CHANNEL = "work_completion";
    private static final int COMPLETION_ID = 1;
    private static final int REQUEST_NOTIFICATIONS = 0x6000;
    private static final int REQUEST_BACKGROUND = 0x6001;
    private static native void nightChanged(boolean dark);
    public boolean darkMode() {
        return (getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
            == android.content.res.Configuration.UI_MODE_NIGHT_YES;
    }
    @Override public void onConfigurationChanged(android.content.res.Configuration next) {
        super.onConfigurationChanged(next);
        nightChanged(darkMode());
    }
    static native void backgroundChanged(boolean enabled);
    static native boolean cancelRun(long ticket);
    // Process-wide: the watch can outlive the Activity. A permission dialog
    // or a visible split-screen window may pause us without hiding the chat.
    private static volatile boolean visible;

    @Override protected void onStart() {
        super.onStart();
        visible = true;
        DesktopService.visible(getApplicationContext(), true);
    }
    @Override protected void onStop() {
        visible = false;
        DesktopService.visible(getApplicationContext(), false);
        super.onStop();
    }

    public void desktopConnected(long owner) {
        runOnUiThread(() -> DesktopService.connected(getApplicationContext(), owner));
    }
    public void desktopWatching(long owner) {
        runOnUiThread(() -> DesktopService.watching(owner));
    }
    public void desktopProgress(long owner, long ticket, int phase, int tools, int queued,
                                int context, long output) {
        runOnUiThread(() -> DesktopService.progress(owner, ticket, phase, tools, queued, context, output));
    }
    public void desktopLost(long owner) {
        runOnUiThread(() -> DesktopService.lost(getApplicationContext(), owner));
    }
    public void disableBackground() {
        runOnUiThread(() -> DesktopService.enable(getApplicationContext(), false));
    }
    public void enableBackground() {
        runOnUiThread(() -> {
            if (!visible || isFinishing() || isDestroyed() || !hasWindowFocus()) return;
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                    != PackageManager.PERMISSION_GRANTED) {
                // A denial must not be followed by another prompt on first send.
                getSharedPreferences("notifications", MODE_PRIVATE).edit().putBoolean("asked", true).apply();
                requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, REQUEST_BACKGROUND);
            } else {
                DesktopService.enable(getApplicationContext(), true);
            }
        });
    }
    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code == REQUEST_BACKGROUND && results.length == 1
                && results[0] == PackageManager.PERMISSION_GRANTED) {
            DesktopService.enable(getApplicationContext(), true);
        }
    }

    // The completion prompt alone can never enable background operation.
    public void requestCompletionPermission() {
        if (Build.VERSION.SDK_INT < 33) return;
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || !hasWindowFocus()) return;
            SharedPreferences prefs = getSharedPreferences("notifications", MODE_PRIVATE);
            if (prefs.getBoolean("asked", false)) return;
            // Also remember an existing grant: don't re-prompt after revocation.
            prefs.edit().putBoolean("asked", true).apply();
            if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                    != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS},
                        REQUEST_NOTIFICATIONS);
            }
        });
    }

    static PendingIntent openChat(Context app) {
        Intent open = new Intent(app, LabActivity.class).setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        return PendingIntent.getActivity(app, 0, open, PendingIntent.FLAG_IMMUTABLE);
    }

    // Called from the reader thread. Reject foreground edges immediately and
    // check again on the main looper in case the user has already returned.
    public void notifyCompletion() {
        if (visible) return;
        Context app = getApplicationContext();
        runOnUiThread(() -> {
            if (visible) return;
            try {
                if (Build.VERSION.SDK_INT >= 33 && app.checkSelfPermission(
                        Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return;
                NotificationManager manager = app.getSystemService(NotificationManager.class);
                if (manager == null || !manager.areNotificationsEnabled()) return;
                NotificationChannel channel = manager.getNotificationChannel(COMPLETION_CHANNEL);
                if (channel == null) {
                    manager.createNotificationChannel(new NotificationChannel(COMPLETION_CHANNEL,
                            "Завершение работы", NotificationManager.IMPORTANCE_DEFAULT));
                } else if (channel.getImportance() == NotificationManager.IMPORTANCE_NONE) {
                    return;
                }
                Notification notification = new Notification.Builder(app, COMPLETION_CHANNEL)
                        .setSmallIcon(android.R.drawable.stat_notify_chat)
                        .setContentTitle("Работа завершена")
                        .setContentText("Откройте Proteus, чтобы посмотреть результат")
                        .setVisibility(Notification.VISIBILITY_PRIVATE)
                        .setContentIntent(openChat(app))
                        .setAutoCancel(true)
                        .build();
                manager.notify(COMPLETION_ID, notification);
            } catch (SecurityException ignored) {
                // The grant can be revoked between the check and notify().
            }
        });
    }

    private final PickerRequests pickers = new PickerRequests();
    public void pick(int kind, long token) {
        runOnUiThread(() -> {
            PickerRequests.Pending request = isFinishing() || isDestroyed()
                    ? null : pickers.start(kind, token);
            if (request == null) {
                Platform.pickerRejected(kind, token);
            } else if (!Platform.launchPicker(this, kind, request.code)) {
                pickers.finish(request.code);
                Platform.pickerRejected(kind, token);
            }
        });
    }
    public byte[] identity(byte[] value) throws Exception {return Platform.identity(getApplicationContext(),value);}
    // The GPUI window survives Activity recreation. Apply its current choice
    // to the new decor as well, without parsing the Rust preference snapshot.
    private static volatile boolean lightSurface;
    public void barIcons(boolean light) {
        lightSurface = light;
        runOnUiThread(this::updateBarIcons);
    }
    @SuppressWarnings("deprecation")
    private void updateBarIcons() {
        if (isDestroyed() || isFinishing()) return;
        if (Build.VERSION.SDK_INT >= 30) {
            android.view.WindowInsetsController bars = getWindow().getInsetsController();
            int mask = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                     | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            if (bars != null) bars.setSystemBarsAppearance(lightSurface ? mask : 0, mask);
        } else {
            View decor = getWindow().getDecorView();
            int mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
            int flags = decor.getSystemUiVisibility();
            decor.setSystemUiVisibility(lightSurface ? flags | mask : flags & ~mask);
            getWindow().setStatusBarColor(lightSurface ? 0xffffffff : 0xff000000);
            getWindow().setNavigationBarColor(lightSurface ? 0xffffffff : 0xff000000);
        }
    }
    public void preferences(String value) {getSharedPreferences("ui",MODE_PRIVATE).edit().putString("appearance",value).apply();}
    public String preferences() {return getSharedPreferences("ui",MODE_PRIVATE).getString("appearance","");}
    // Keep the original file and bare peer keys for upgrades from 0.2.32+.
    public String sidebarState(String key) {
        return getSharedPreferences("last_chats", MODE_PRIVATE).getString(key, "");
    }
    public void sidebarState(String key, String value) {
        SharedPreferences.Editor editor = getSharedPreferences("last_chats", MODE_PRIVATE).edit();
        if (key.isEmpty()) editor.clear(); // Explicit reset of an unreadable pairing file.
        else if (value.isEmpty()) editor.remove(key);
        else editor.putString(key, value);
        editor.apply();
    }
    @Override protected void onActivityResult(int code,int result,Intent data) {
        super.onActivityResult(code,result,data);
        PickerRequests.Pending request = pickers.finish(code);
        if (request != null) {
            Platform.result(getApplicationContext(), request.kind, request.token,
                    result == RESULT_OK ? data : null);
        }
    }

    @Override public void surfaceCreated(SurfaceHolder holder) {
        surface(holder.getSurface(), getResources().getDisplayMetrics().density);
    }
    @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        surfaceCreated(holder);
    }
    @Override public void surfaceDestroyed(SurfaceHolder holder) {
        // Synchronous: the renderer must release this Surface before we return.
        surface(null, 0);
    }
    @Override protected void onResume() {
        super.onResume();
        updateBarIcons();
        active(true, android.animation.ValueAnimator.areAnimatorsEnabled());
    }
    @Override protected void onPause() {
        active(false, false);
        super.onPause();
    }
    @Override protected void onDestroy() {
        try {
            // The Rust chat can outlive this Activity. An actual finish
            // retires this request; recreation keeps the saved token.
            if (isFinishing()) {
                PickerRequests.Pending request = pickers.take();
                if (request != null) Platform.pickerCancelled(request.kind, request.token);
            }
        } finally {
            super.onDestroy();
        }
    }
    @Override protected void onSaveInstanceState(Bundle state) {
        state.putInt("pickerNext", pickers.next);
        if (pickers.pending != null) {
            state.putInt("pickerCode", pickers.pending.code);
            state.putInt("pickerKind", pickers.pending.kind);
            state.putLong("pickerToken", pickers.pending.token);
        }
        super.onSaveInstanceState(state);
    }
    @Override public void onBackPressed() {
        if (!back()) super.onBackPressed();
    }
    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        // The InputConnection handles text (also hardware typing). Forward
        // only unconsumed keys; leave Back and system shortcuts to Android.
        if (super.dispatchKeyEvent(event)) return true;
        if (event.isSystem() || event.getAction() == KeyEvent.ACTION_MULTIPLE) return false;
        hardwareKey(event.getKeyCode(), event.getAction(), event.getMetaState());
        return true;
    }
    private SurfaceView drawerView;
    private boolean drawerEnabled;
    public void drawerEdge(boolean enabled) {
        runOnUiThread(() -> {
            drawerEnabled = enabled;
            updateDrawerEdge();
        });
    }
    // On gesture-nav phones keep system Back everywhere except a short
    // left-hand handle on the chat. Android limits exclusions to 200dp.
    @SuppressWarnings("deprecation") // API 29 also exposes getSystemGestureInsets.
    private void updateDrawerEdge() {
        if (drawerView == null || Build.VERSION.SDK_INT < 29) return;
        float density = getResources().getDisplayMetrics().density;
        int center = drawerView.getHeight() / 2;
        int half = Math.min(center, Math.round(98 * density));
        // Back sensitivity varies with the phone's settings. A fixed 24dp
        // strip leaves a band where the same swipe unexpectedly exits chat.
        WindowInsets insets = drawerView.getRootWindowInsets();
        int edge = insets == null ? 0 : insets.getSystemGestureInsets().left;
        int width = Math.max(Math.round(40 * density), edge);
        drawerView.setSystemGestureExclusionRects(drawerEnabled && half > 0
            ? java.util.Collections.singletonList(new Rect(0, center - half,
                    width, center + half))
            : java.util.Collections.emptyList());
    }
    private static boolean forwardTouch(View view, MotionEvent event) {
        int action = event.getActionMasked();
        int first = event.getActionIndex();
        int end = first + 1;
        if (action == MotionEvent.ACTION_MOVE || action == MotionEvent.ACTION_CANCEL) {
            first = 0;
            end = event.getPointerCount();
        }
        // Palm rejection can cancel only the pointer that went up.
        int forwardedAction = Build.VERSION.SDK_INT >= 33
                && action == MotionEvent.ACTION_POINTER_UP
                && (event.getFlags() & MotionEvent.FLAG_CANCELED) != 0
                ? MotionEvent.ACTION_CANCEL : action;
        boolean handled = false;
        for (int i = first; i < end; i++) {
            handled |= touch(forwardedAction, event.getPointerId(i), event.getX(i), event.getY(i));
        }
        return handled;
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) getWindow().getDecorView().requestApplyInsets();
    }

    // Android dispatches the *destination* insets before the first animated
    // frame. Don't jump to them and back. Follow the actual IME, including
    // interactive dismissal, interruptions and the system animation scale.
    @android.annotation.TargetApi(30)
    private static final class KeyboardInsets extends WindowInsetsAnimation.Callback
            implements View.OnApplyWindowInsetsListener {
        private WindowInsetsAnimation current;
        private int destination;

        KeyboardInsets() { super(DISPATCH_MODE_CONTINUE_ON_SUBTREE); }

        @Override public void onPrepare(WindowInsetsAnimation animation) {
            if ((animation.getTypeMask() & WindowInsets.Type.ime()) != 0) current = animation;
        }

        @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets insets) {
            android.graphics.Insets bars = insets.getInsetsIgnoringVisibility(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            systemBars(bars.top, bars.right, bars.bottom, bars.left);
            destination = insets.getInsets(WindowInsets.Type.ime()).bottom;
            if (current == null) imeHeight(destination);
            return view.onApplyWindowInsets(insets);
        }

        @Override public WindowInsets onProgress(WindowInsets insets,
                                                List<WindowInsetsAnimation> running) {
            if (current != null) imeHeight(insets.getInsets(WindowInsets.Type.ime()).bottom);
            return insets;
        }

        @Override public void onEnd(WindowInsetsAnimation animation) {
            if (animation == current) {
                current = null;
                imeHeight(destination);
            }
        }
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        attach(getApplicationContext());
        if (state != null) {
            pickers.next = state.getInt("pickerNext", PickerRequests.FIRST);
            if (state.containsKey("pickerCode")) {
                pickers.pending = new PickerRequests.Pending(state.getInt("pickerCode"),
                        state.getInt("pickerKind"), state.getLong("pickerToken"));
            }
        }
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, () -> {
                    if (!back()) moveTaskToBack(true);
                });
        }
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        SurfaceView content = new SurfaceView(this);
        content.getHolder().addCallback(this);
        content.setOnTouchListener(LabActivity::forwardTouch);
        drawerView = content;
        content.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> updateDrawerEdge());
        setContentView(content);
        View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            KeyboardInsets keyboard = new KeyboardInsets();
            decor.setOnApplyWindowInsetsListener(keyboard);
            decor.setWindowInsetsAnimationCallback(keyboard);
            decor.requestApplyInsets();
        } else {
            Rect frame = new Rect();
            int[] origin = new int[2];
            decor.getViewTreeObserver().addOnGlobalLayoutListener(() -> {
                decor.getWindowVisibleDisplayFrame(frame);
                View root = decor.getRootView();
                root.getLocationOnScreen(origin);
                int height = root.getHeight();
                // The visible frame is in screen coordinates, including in split screen.
                long hidden = (long) origin[1] + height - frame.bottom;
                imeHeight(hidden > height / 5 ? (int) Math.min(hidden, height) : 0);
            });
        }
    }
}

/** Activity-result codes own the originating token, not the newest caller. */
final class PickerRequests {
    static final int FIRST = 0x5000, LAST = 0x5fff;
    int next = FIRST;
    Pending pending;

    static final class Pending {
        final int code, kind;
        final long token;
        Pending(int code, int kind, long token) {
            this.code = code;
            this.kind = kind;
            this.token = token;
        }
    }

    Pending start(int kind, long token) {
        if (pending != null) return null;
        int code = next;
        next = next == LAST ? FIRST : next + 1;
        return pending = new Pending(code, kind, token);
    }

    Pending finish(int code) {
        if (pending == null || pending.code != code) return null;
        return take();
    }

    Pending take() {
        Pending result = pending;
        pending = null;
        return result;
    }
}
