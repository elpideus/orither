package scale.app;

import android.app.Application;
import android.content.res.Resources;

public class App extends Application {
    /** What an app keeps that asks once, as its process starts. */
    static int systemAtStart, applicationAtStart;

    @Override
    public void onCreate() {
        super.onCreate();
        systemAtStart = Resources.getSystem().getDisplayMetrics().densityDpi;
        applicationAtStart = getResources().getDisplayMetrics().densityDpi;
    }
}
