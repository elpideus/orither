package dev.orither.stage

import android.os.Bundle
import dev.orither.R
import dev.orither.ui.splash

/**
 * The stage as the app starts, behind the splash. Android shows that only where the stage is not open yet:
 *
 *     adb shell am force-stop dev.orither
 *     adb shell am start -n dev.orither/.stage.StartActivity --es scene ready
 *
 * It takes what [StageActivity] takes, and `ready 2000` is a phone that knows nothing for so long.
 */
class StartActivity : StageActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        setTheme(R.style.Theme_Orither)
        super.onCreate(savedInstanceState)
        splash(backend.ready::value)
    }
}
