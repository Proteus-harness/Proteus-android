package dev.proteus.gpuilab;

import android.graphics.Rect;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import dev.gpui.mobile.GpuiInputActivity;

/** Only report insets. On edge-to-edge Android the NativeActivity content
 * rectangle does not always include the keyboard. No app UI lives here. */
public final class LabActivity extends GpuiInputActivity {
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

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            decor.setOnApplyWindowInsetsListener((view, insets) -> {
                imeHeight(insets.getInsets(WindowInsets.Type.ime()).bottom);
                return view.onApplyWindowInsets(insets);
            });
            decor.requestApplyInsets();
        } else {
            Rect frame = new Rect();
            decor.getViewTreeObserver().addOnGlobalLayoutListener(() -> {
                decor.getWindowVisibleDisplayFrame(frame);
                int height = decor.getRootView().getHeight();
                int hidden = height - frame.bottom;
                imeHeight(hidden > height / 5 ? hidden : 0);
            });
        }
    }
}
