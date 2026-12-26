package dev.orither.engine

import android.content.Context
import android.content.pm.PackageManager

/** How often the engine looks whether the app is still on the phone. One look is one question to Android. */
internal const val LOOK_EVERY_MS = 20_000L
/** An update may take the app away for a moment, so it has to be missing this many looks in a row. */
internal const val LOOKS_MISSING = 3

/**
 * Returns once the app is gone for good, looking at it after each [pause]. One that was never seen
 * is not gone: it may be there for another user of the phone only, and this asks as the first one.
 */
internal fun untilRemoved(isInstalled: () -> Boolean, pause: () -> Unit) {
    var seen = false
    var missing = 0
    while (missing < LOOKS_MISSING) {
        pause()
        val there = isInstalled()
        seen = seen || there
        missing = if (there || !seen) 0 else missing + 1
    }
}

/** Whether Android knows the app [name]. Only its clear no counts: it may be busy, or on its way down. */
internal fun Context.hasApp(name: String): Boolean = try {
    packageManager.getPackageInfo(name, 0)
    true
} catch (_: PackageManager.NameNotFoundException) {
    false
} catch (_: RuntimeException) {
    true
}
