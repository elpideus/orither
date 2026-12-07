package dev.orither.feature

import android.app.ActivityManager
import android.content.Context

/**
 * Whether Orither is on the phone's screen, the main case in which Android lets an app start
 * another's screen. From the background it drops the start without an error, so a feature that
 * cannot use the engine checks this first and says so instead of seeming to work.
 */
internal fun onScreen(context: Context): Boolean {
    val state = ActivityManager.RunningAppProcessInfo().also(ActivityManager::getMyMemoryState)
    return state.importance <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
}
