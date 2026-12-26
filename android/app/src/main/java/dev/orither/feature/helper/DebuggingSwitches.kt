package dev.orither.feature.helper

import android.content.Context
import android.os.Build
import android.provider.Settings
import androidx.core.content.edit

/** From Android 17 on an app may read 0 for these whatever they are. */
private const val HIDDEN_SINCE = 37
private const val CHANGED = "developer-changed"

/**
 * Developer options and USB debugging, as far as an app may know them: "1", "0", or "" where the
 * phone does not say. Later versions of Android 17 answer 0 for both whatever they are, but still
 * tell of each change. The engine runs only with Developer options on, so one change since it last
 * ran means that the person turned them off.
 */
internal class DebuggingSwitches(context: Context) {
    private val resolver = context.contentResolver
    private val memory = context.getSharedPreferences("switched", Context.MODE_PRIVATE)

    fun developer(): String = known(read(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED), Build.VERSION.SDK_INT, memory.getBoolean(CHANGED, false))

    fun usb(): String = known(read(Settings.Global.ADB_ENABLED), Build.VERSION.SDK_INT, changed = false)

    /** The person changed Developer options. */
    fun developerChanged() = memory.edit { putBoolean(CHANGED, !memory.getBoolean(CHANGED, false)) }

    /** The engine runs, so Developer options are on. */
    fun engineRuns() {
        if (memory.getBoolean(CHANGED, false)) memory.edit { remove(CHANGED) }
    }

    private fun read(name: String) = runCatching { Settings.Global.getString(resolver, name) }.getOrNull().orEmpty()

    companion object {
        /** What a switch that reads [value] is, on Android [sdk], when it was [changed] since it was on for certain. */
        fun known(value: String, sdk: Int, changed: Boolean): String = if (value == "0" && sdk >= HIDDEN_SINCE && !changed) "" else value
    }
}

/**
 * Wireless debugging, which later versions of Android 17 also tell an app is off, whatever it is, until it
 * changes while the app runs. From then on they tell the truth. Before, it is what Orither set or found out.
 */
internal class HiddenSwitch(private val read: () -> Boolean) {
    /** Null as long as Orither cannot tell. */
    @Volatile var known: Boolean? = null
    @Volatile private var isTold = false

    val isOn: Boolean get() = read() || !isTold && known == true
    val isCertain: Boolean get() = read() || isTold || known != null

    fun changed() {
        isTold = true
    }
}
