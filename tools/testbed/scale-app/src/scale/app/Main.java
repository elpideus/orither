package scale.app;

import android.app.Activity;
import android.content.Context;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.os.Build;
import android.os.Bundle;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Display;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Says which density each place gives where an app may ask for one, and draws a square of 100 dp by each.
 * A tap at the bottom turns it: on the left upright, on the right on its side. All goes to the log as "Scale" too.
 */
public class Main extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(new Squares(this));
        say("made");
    }

    @Override
    public void onConfigurationChanged(Configuration now) {
        super.onConfigurationChanged(now);
        say("changed");
    }

    private void say(String what) {
        StringBuilder all = new StringBuilder(getClass().getSimpleName() + " " + what + " display=" + display().getDisplayId() + " process=" + android.os.Process.myPid());
        densities().forEach((name, dpi) -> all.append(" | ").append(name).append("=").append(dpi));
        Log.i("Scale", all.toString());
    }

    @SuppressWarnings("deprecation")
    private Display display() {
        return getWindowManager().getDefaultDisplay();
    }

    @SuppressWarnings("deprecation")
    Map<String, Integer> densities() {
        Map<String, Integer> all = new LinkedHashMap<>();
        all.put("activity", dpi(this));
        all.put("activity configuration", getResources().getConfiguration().densityDpi);
        if (Build.VERSION.SDK_INT >= 31) all.put("window context", dpi(createWindowContext(display(), WindowManager.LayoutParams.TYPE_APPLICATION, null)));
        all.put("activity's display", real(display()));
        all.put("application", dpi(getApplicationContext()));
        all.put("application configuration", getApplicationContext().getResources().getConfiguration().densityDpi);
        Display applications = ((WindowManager) getApplicationContext().getSystemService(Context.WINDOW_SERVICE)).getDefaultDisplay();
        all.put("application's display", real(applications));
        DisplayMetrics metrics = new DisplayMetrics();
        applications.getMetrics(metrics);
        all.put("the same by getMetrics()", metrics.densityDpi);
        if (Build.VERSION.SDK_INT >= 34) {
            WindowManager windows = getApplicationContext().getSystemService(WindowManager.class);
            all.put("application's window metrics", Math.round(windows.getMaximumWindowMetrics().getDensity() * 160));
        }
        all.put("DENSITY_DEVICE_STABLE", DisplayMetrics.DENSITY_DEVICE_STABLE);
        all.put("getSystem()", Resources.getSystem().getDisplayMetrics().densityDpi);
        all.put("getSystem() configuration", Resources.getSystem().getConfiguration().densityDpi);
        all.put("getSystem() at start", App.systemAtStart);
        all.put("application at start", App.applicationAtStart);
        return all;
    }

    private static int dpi(Context context) {
        return context.getResources().getDisplayMetrics().densityDpi;
    }

    @SuppressWarnings("deprecation")
    private static int real(Display display) {
        DisplayMetrics metrics = new DisplayMetrics();
        display.getRealMetrics(metrics);
        return metrics.densityDpi;
    }

    private final class Squares extends View {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private float x = -1, y = -1;

        Squares(Context context) {
            super(context);
        }

        @Override
        protected void onSizeChanged(int width, int height, int before, int beforeHeight) {
            Log.i("Scale", "size " + width + "x" + height + " at " + dpi(getContext()) + " dpi");
        }

        @Override
        protected void onDraw(Canvas canvas) {
            canvas.drawColor(Color.WHITE);
            // A frame at the very edge shows what of the picture is missing or empty.
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(8);
            paint.setColor(Color.RED);
            canvas.drawRect(4, 4, getWidth() - 4, getHeight() - 4, paint);
            float unit = dpi(getContext()) / 160f, left = 16 * unit, top = 40 * unit, tallest = 0;
            paint.setTextSize(13 * unit);
            for (Map.Entry<String, Integer> one : densities().entrySet()) {
                float side = 100 * one.getValue() / 160f, wide = Math.max(side, paint.measureText(one.getKey())) + 16 * unit;
                if (left + wide > getWidth()) {
                    left = 16 * unit;
                    top += tallest + 40 * unit;
                    tallest = 0;
                }
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(one.getValue() == dpi(Main.this) ? Color.rgb(40, 130, 70) : Color.rgb(190, 60, 50));
                canvas.drawRect(left, top, left + side, top + side, paint);
                paint.setColor(Color.BLACK);
                canvas.drawText(one.getKey(), left, top - 18 * unit, paint);
                canvas.drawText(one.getValue() + " dpi", left, top - 4 * unit, paint);
                left += wide;
                tallest = Math.max(tallest, side);
            }
            paint.setColor(Color.BLUE);
            if (x >= 0) canvas.drawCircle(x, y, 6 * unit, paint);
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            // As apps do: one that turns while it is pressed gets no release for it, and Android then swallows the next press
            if (event.getAction() != MotionEvent.ACTION_UP) return true;
            x = event.getX();
            y = event.getY();
            Log.i("Scale", "tap " + Math.round(x) + "," + Math.round(y) + " of " + getWidth() + "x" + getHeight());
            if (y > getHeight() * 0.9f) {
                setRequestedOrientation(x < getWidth() / 2f ? ActivityInfo.SCREEN_ORIENTATION_PORTRAIT : ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE);
            }
            invalidate();
            return true;
        }
    }
}
