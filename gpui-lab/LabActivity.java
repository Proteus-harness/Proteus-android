package dev.proteus.gpuilab;

import android.content.Context;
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

    private volatile long picker;
    public void pick(int kind, long token) {picker=token;Platform.pick(this,kind,token);}
    public byte[] identity(byte[] value) throws Exception {return Platform.identity(getApplicationContext(),value);}
    public void preferences(String value) {getSharedPreferences("ui",MODE_PRIVATE).edit().putString("appearance",value).apply();}
    public String preferences() {return getSharedPreferences("ui",MODE_PRIVATE).getString("appearance","");}
    @Override protected void onActivityResult(int kind,int result,Intent data) {
        super.onActivityResult(kind,result,data);
        if(kind>=Platform.PICK_FILE && kind<=Platform.SCAN) {
            Platform.result(getApplicationContext(),kind,picker,result==RESULT_OK?data:null);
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
        active(true, android.animation.ValueAnimator.areAnimatorsEnabled());
    }
    @Override protected void onPause() {
        active(false, false);
        super.onPause();
    }
    @Override protected void onSaveInstanceState(Bundle state) {
        state.putLong("picker", picker);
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

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        attach(getApplicationContext());
        if (state != null) picker = state.getLong("picker");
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
        setContentView(content);
        View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            decor.setOnApplyWindowInsetsListener((view, insets) -> {
                android.graphics.Insets bars = insets.getInsetsIgnoringVisibility(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                systemBars(bars.top, bars.right, bars.bottom, bars.left);
                imeHeight(insets.getInsets(WindowInsets.Type.ime()).bottom);
                return view.onApplyWindowInsets(insets);
            });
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
