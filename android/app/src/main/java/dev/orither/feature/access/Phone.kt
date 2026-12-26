package dev.orither.feature.access

import android.app.AppOpsManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.Process
import android.provider.Settings
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import dev.orither.FULL_APP
import dev.orither.feature.control.CONTROL
import dev.orither.feature.control.ControlService
import dev.orither.feature.notifications.listening
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow

private const val MEMORY = "access"
private const val UNLOCKED = "unlocked"
private const val REFUSED = "refused"
private const val AUTOSTART_SHOWN = "autostart-shown"

/** Settings.Secure.ENABLED_NOTIFICATION_LISTENERS, which Android keeps to itself. */
private const val LISTENERS = "enabled_notification_listeners"

/** What Android sends as the list of apps it lets run in the background changes, which it keeps to itself too. */
private const val BATTERY_CHANGED = "android.os.action.POWER_SAVE_WHITELIST_CHANGED"
private const val ALL_FILES_OP = "android:manage_external_storage"
private const val PROJECT_MEDIA_OP = "android:project_media"
private const val MIUI_AUTOSTART = 10008
private const val MIUI_BACKGROUND_WINDOWS = 10021

/** Makers whose phones keep an app from starting by itself until the person switches that on for it. */
internal enum class Maker {
    XIAOMI, OPPO, REALME, ONEPLUS, VIVO, HUAWEI, HONOR;

    companion object {
        /** By [manufacturer], as `Build.MANUFACTURER` has it. Null for a maker with no such switch. */
        fun of(manufacturer: String): Maker? = entries.find { it.name.equals(manufacturer, ignoreCase = true) }
    }
}

/** Reads what decides what works on this phone, and says when it may have changed. */
internal class Phone(private val context: Context) {
    private val packages = context.packageManager
    private val memory = context.getSharedPreferences(MEMORY, Context.MODE_PRIVATE)
    private val ops = context.getSystemService(AppOpsManager::class.java)
    private val maker = Maker.of(Build.MANUFACTURER)
    private val asked: Set<String> = packages.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS)
        .requestedPermissions.orEmpty().toSet()

    fun facts(engine: Boolean, turnedOff: Set<What>, keptFrom: String?): Facts {
        val listener = listening(context)
        val accessibility = ControlService.running.value != null
        // Android has let Orither have one of the switches it keeps from sideloaded apps, so it lets it have all.
        if (listener || accessibility) unlocked(true)
        return Facts(
            sdk = Build.VERSION.SDK_INT,
            full = FULL_APP,
            turnedOff = turnedOff,
            engine = engine,
            held = asked.filterTo(HashSet()) { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED },
            listener = listener,
            accessibility = accessibility,
            restricted = restricted(),
            allFiles = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && Environment.isExternalStorageManager(),
            battery = context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName),
            autostart = autostart(),
            backgroundWindows = if (maker == Maker.XIAOMI) miuiOp(MIUI_BACKGROUND_WINDOWS) else true,
            projectMedia = ops.checkOpNoThrow(PROJECT_MEDIA_OP, Process.myUid(), context.packageName) == AppOpsManager.MODE_ALLOWED,
            keptFrom = keptFrom,
            hasCamera = packages.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY),
            hasMicrophone = packages.hasSystemFeature(PackageManager.FEATURE_MICROPHONE),
        )
    }

    /** Whether the accessibility service is on in Android's settings. Some phones leave it on there after they stopped it. */
    val turnedOn: Boolean
        get() = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).orEmpty()
            .split(':').any { ComponentName.unflattenFromString(it) == CONTROL }

    /** Whether Android has refused Orither a switch it keeps from apps installed from a file: only then does it offer to allow them. */
    val refused: Boolean get() = memory.getBoolean(REFUSED, false)

    /**
     * The person is back from the page for [need]. Some of what they did there the phone does not
     * tell, so it is taken as done until it shows that it was not.
     */
    fun returned(need: String) = when (need) {
        Need.RESTRICTED_SETTINGS -> if (refused) unlocked(true) else memory.edit { putBoolean(REFUSED, true) }
        // Still off after its own page: Android refused it, so the restriction stands after all.
        Need.NOTIFICATION_ACCESS -> unlocked(listening(context))
        Need.ACCESSIBILITY -> unlocked(turnedOn)
        Need.AUTOSTART -> memory.edit { putBoolean(AUTOSTART_SHOWN, true) }
        else -> Unit
    }

    private fun unlocked(done: Boolean) {
        if (memory.getBoolean(UNLOCKED, false) != done) memory.edit { putBoolean(UNLOCKED, done) }
    }

    /**
     * Android 13 and later keep notification access and accessibility from an app installed from a
     * file, until the person allows "restricted settings" in its app info. Whether they have is
     * not for the app to read, so it goes by how it was installed and by what worked since.
     */
    private fun restricted(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || memory.getBoolean(UNLOCKED, false)) return false
        val source = runCatching { packages.getInstallSourceInfo(context.packageName).packageSource }.getOrNull()
        return source == PackageInstaller.PACKAGE_SOURCE_LOCAL_FILE || source == PackageInstaller.PACKAGE_SOURCE_DOWNLOADED_FILE
    }

    /** Whether Orither may start by itself: true where the maker has no switch for it, null when the phone does not say. */
    private fun autostart(): Boolean? {
        if (maker == null) return true
        val told = if (maker == Maker.XIAOMI) miuiOp(MIUI_AUTOSTART) ?: miuiAutostart() else null
        return told ?: true.takeIf { memory.getBoolean(AUTOSTART_SHOWN, false) }
    }

    /** One of the app-ops Xiaomi adds to Android's, which have numbers and no names. Null when it cannot be read. */
    private fun miuiOp(op: Int): Boolean? = runCatching {
        val check = AppOpsManager::class.java.getMethod("checkOpNoThrow", Int::class.java, Int::class.java, String::class.java)
        check.invoke(ops, op, Process.myUid(), context.packageName) == AppOpsManager.MODE_ALLOWED
    }.getOrNull()

    /** The same switch, asked of the class behind Xiaomi's own page. */
    private fun miuiAutostart(): Boolean? = runCatching {
        val check = Class.forName("android.miui.AppOpsUtils").getMethod("getApplicationAutoStart", Context::class.java, String::class.java)
        check.invoke(null, context, context.packageName) == AppOpsManager.MODE_ALLOWED
    }.getOrNull()

    /**
     * Something [facts] reads may have changed. Android tells of each in its own way: settings by an
     * observer, permissions by their app-ops, the battery list by a broadcast.
     */
    fun changes(): Flow<Unit> = callbackFlow {
        val handler = Handler(Looper.getMainLooper())
        val settings = object : ContentObserver(handler) {
            override fun onChange(selfChange: Boolean) {
                trySend(Unit)
            }
        }
        listOf(LISTENERS, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).forEach {
            context.contentResolver.registerContentObserver(Settings.Secure.getUriFor(it), false, settings)
        }
        val watched = AppOpsManager.OnOpChangedListener { _, _ -> trySend(Unit) }
        (asked.mapNotNull(AppOpsManager::permissionToOp) + ALL_FILES_OP + PROJECT_MEDIA_OP).toSet().forEach {
            // Not every Android version has every one.
            runCatching { ops.startWatchingMode(it, context.packageName, watched) }
        }
        val battery = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                trySend(Unit)
            }
        }
        ContextCompat.registerReceiver(context, battery, IntentFilter(BATTERY_CHANGED), ContextCompat.RECEIVER_NOT_EXPORTED)
        awaitClose {
            context.contentResolver.unregisterContentObserver(settings)
            ops.stopWatchingMode(watched)
            context.unregisterReceiver(battery)
        }
    }
}
