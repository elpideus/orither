package dev.orither.ui

import android.animation.TimeAnimator
import android.animation.ValueAnimator
import android.os.Build
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewTreeObserver
import android.view.animation.PathInterpolator
import android.window.SplashScreenView
import androidx.activity.ComponentActivity
import androidx.annotation.RequiresApi
import kotlin.math.min
import kotlin.math.roundToInt

/** How long a phone that knows nothing yet may keep the splash. */
private const val AT_MOST_MS = 3_000L
private const val RELEASE_MS = 280L
private const val LONGEST_FRAME_MS = 20L

/**
 * Keeps what `Theme.Orither.Start` shows until there is something to see instead, which [ready] says, and then
 * lets it go. An app that is ready from its first frame on waits for nothing here, not even for the mark to
 * have arrived. From Android 12 on it goes in its own way, and before that in Android's.
 */
internal fun ComponentActivity.splash(ready: () -> Boolean) {
    // It also keeps Android from having the mark on for a while longer, to be seen moving.
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) splashScreen.setOnExitAnimationListener { splash ->
        // The page is there and takes touches, but its first frames still take all the time there is.
        Looper.myQueue().addIdleHandler {
            release(splash)
            false
        }
    }
    if (ready()) return
    val page = findViewById<View>(android.R.id.content)
    val latest = SystemClock.uptimeMillis() + AT_MOST_MS
    // The splash stays for as long as the page draws nothing.
    page.viewTreeObserver.addOnPreDrawListener(
        object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                if (!ready() && SystemClock.uptimeMillis() < latest) return false
                page.viewTreeObserver.removeOnPreDrawListener(this)
                return true
            }
        },
    )
}

/** The mark comes a little nearer and fades, and the ground with it. The page under them takes touches already. */
@RequiresApi(Build.VERSION_CODES.S)
private fun release(splash: SplashScreenView) {
    if (!ValueAnimator.areAnimatorsEnabled()) return splash.remove()
    val ground = splash.background?.mutate()
    val mark = splash.iconView
    // Out of Motion.kt.
    val ease = PathInterpolator(0.2f, 0.7f, 0.3f, 1f)
    var gone = 0L
    TimeAnimator().apply {
        setTimeListener { fade, _, since ->
            // A frame that comes late holds the fade up. By the clock it would leave a gap in it.
            gone += min(since, LONGEST_FRAME_MS)
            val left = 1 - ease.getInterpolation(min(gone.toFloat() / RELEASE_MS, 1f))
            // Each by itself: what moves lies on a surface of its own, which would not fade with the splash.
            ground?.alpha = (255 * left).roundToInt()
            mark?.apply {
                alpha = left
                scaleX = 1.08f - 0.08f * left
                scaleY = scaleX
            }
            if (gone < RELEASE_MS) return@setTimeListener
            fade.cancel()
            splash.remove()
        }
        start()
    }
}
