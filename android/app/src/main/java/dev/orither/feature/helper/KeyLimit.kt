package dev.orither.feature.helper

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.engine.DEFAULT_KEY_TIMEOUT_MS
import dev.orither.feature.cancelApart
import dev.orither.feature.notifyApart

private const val TAG = "Orither"
private const val TIMEOUT = "adb_allowed_connection_time"
private const val CHANNEL = "helper"
private const val NOTIFICATION = 7

private const val TOLD = "told"
private const val DECLINED = "declined"
private const val OURS = "ours"
private const val PREVIOUS = "previous"
private const val RESET = "reset"

/**
 * Android forgets a computer 7 days after it last reached the phone over USB, and Wi-Fi does not
 * count, so a phone far from its computer would lose its way back to the engine within a week.
 * Once the app may write secure settings, it turns that limit off, after telling the person once
 * with a notification, or on the app's own screen if they get none. "Keep the 7-day limit" undoes
 * it. It only ever undoes its own change, and leaves the limit alone once the person changes it.
 * Once nothing needs it off any more, by [wanted], it goes back too ([release]).
 */
internal class KeyLimit(private val context: Context, private val wanted: () -> Boolean = { true }) {
    private val resolver = context.contentResolver
    private val memory = context.getSharedPreferences("key-limit", Context.MODE_PRIVATE)

    private fun granted() =
        context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED

    /** Whether Orither keeps the limit off, which the app's screen says and offers to undo. */
    val isOff: Boolean get() = granted() && memory.getBoolean(OURS, false) && !memory.getBoolean(DECLINED, false)

    /** Whether the person still has to be told, on the app's screen, before Orither turns the limit off. */
    val owesNotice: Boolean get() = granted() && !memory.getBoolean(TOLD, false) && !memory.getBoolean(DECLINED, false)

    /** Turning off Developer options puts the limit back. That was Android, not the person, so Orither turns it off again. */
    fun resetByAndroid() = memory.edit { putBoolean(RESET, true) }

    /** The app's screen showed the notice. */
    fun toldOnScreen() {
        memory.edit { putBoolean(TOLD, true) }
        apply()
    }

    @Synchronized
    fun apply() {
        if (!granted() || !wanted() || memory.getBoolean(DECLINED, false)) return
        if (DebuggingSwitches(context).developer() == "0") return resetByAndroid()
        if (!memory.getBoolean(TOLD, false)) {
            if (!notify()) return
            memory.edit { putBoolean(TOLD, true) }
        }
        // An app may not read this hidden setting on every Android version. Writing it is allowed.
        val current = runCatching { Settings.Global.getString(resolver, TIMEOUT) }.getOrNull()
        if (current == "0") return
        if (memory.getBoolean(OURS, false) && current != null && !memory.getBoolean(RESET, false)) {
            // Orither turned it off and someone turned it back on: the person, in Developer options.
            Log.i(TAG, "the person put the 7-day limit back")
            memory.edit { putBoolean(DECLINED, true) }
            return
        }
        val previous = if (memory.getBoolean(OURS, false)) memory.getString(PREVIOUS, "") else current.orEmpty()
        if (runCatching { Settings.Global.putLong(resolver, TIMEOUT, 0) }.isFailure) return
        memory.edit { putBoolean(OURS, true).putString(PREVIOUS, previous).putBoolean(RESET, false) }
    }

    /** Puts the limit back as it was, if it is still Orither's doing, and stops keeping it off. */
    @Synchronized
    fun keep() {
        memory.edit { putBoolean(DECLINED, true) }
        putBack()
    }

    /** Puts the limit back because nothing needs it off now. The next computer turns it off again, and the person hears of it again. */
    @Synchronized
    fun release() {
        putBack()
        memory.edit { remove(TOLD).remove(RESET).remove(PREVIOUS) }
    }

    private fun putBack() {
        context.getSystemService(NotificationManager::class.java).cancelApart(NOTIFICATION)
        if (!memory.getBoolean(OURS, false)) return
        val current = runCatching { Settings.Global.getString(resolver, TIMEOUT) }.getOrNull()
        if (current == null || current == "0") {
            val previous = memory.getString(PREVIOUS, "")?.toLongOrNull()?.takeIf { it > 0 } ?: DEFAULT_KEY_TIMEOUT_MS
            runCatching { Settings.Global.putLong(resolver, TIMEOUT, previous) }
        }
        memory.edit { putBoolean(OURS, false) }
    }

    /** Posts the notice. False when the person gets no notifications from Orither, so it was not told. */
    private fun notify(): Boolean {
        val notifications = context.getSystemService(NotificationManager::class.java)
        if (!notifications.areNotificationsEnabled()) return false
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.helper_channel), NotificationManager.IMPORTANCE_LOW),
        )
        if (notifications.getNotificationChannel(CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE) return false
        val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val keep = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, KeepLimitReceiver::class.java),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val text = context.getString(R.string.limit_about)
        val notice = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.limit_title))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .addAction(Notification.Action.Builder(null, context.getString(R.string.limit_keep), keep).build())
        return runCatching { notifications.notifyApart(NOTIFICATION, notice) }.isSuccess
    }
}

/** "Keep the 7-day limit" on the notice. */
class KeepLimitReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = KeyLimit(context).keep()
}
