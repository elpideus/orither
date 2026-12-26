package dev.orither.feature

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.control.ControlService

private const val CHANNEL = "steps"

/** Where something a computer asked for showed on the phone. */
internal enum class Shown(val id: String) { SCREEN("screen"), NOTIFICATION("notification") }

/** Whether Android lets Orither open something now: while it shows, or while its accessibility service runs. */
internal fun mayComeForward(context: Context): Boolean = onScreen(context) || ControlService.running.value != null

/**
 * Opens [screen] on the phone's own display, from the background too: by the engine, or by Orither
 * itself where Android lets it. False where neither can, as Android would drop the start with no error.
 */
internal suspend fun openOnPhone(context: Context, engine: EngineClient, screen: Intent): Boolean {
    if (runCatching { engine.startActivity(arguments(screen)) }.getOrDefault(false)) return true
    if (!mayComeForward(context)) return false
    context.startActivity(screen.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    return true
}

/** What `am start` takes for [screen], whose extras are all text. */
internal fun arguments(screen: Intent): List<String> = buildList {
    screen.action?.let { addAll(listOf("-a", it)) }
    screen.categories?.forEach { addAll(listOf("-c", it)) }
    screen.component?.let { addAll(listOf("-n", it.flattenToShortString())) }
    screen.data?.let { addAll(listOf("-d", it.toString())) }
    screen.type?.let { addAll(listOf("-t", it)) }
    screen.extras?.let { extras -> extras.keySet().forEach { addAll(listOf("--es", it, extras.getString(it).orEmpty())) } }
}

/**
 * Shows [screen] because a computer asked for it: at once where Android lets Orither, and
 * otherwise as a notification with these words that opens it. Throws when the phone can do neither.
 */
internal fun bringForward(context: Context, screen: Intent, notification: Int, title: String, text: String): Shown {
    if (mayComeForward(context)) {
        context.startActivity(screen.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        return Shown.SCREEN
    }
    val notifications = context.getSystemService(NotificationManager::class.java)
    notifications.createNotificationChannel(
        NotificationChannel(CHANNEL, context.getString(R.string.steps_channel), NotificationManager.IMPORTANCE_HIGH),
    )
    val shows = notifications.areNotificationsEnabled() &&
        notifications.getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE
    check(shows) { "Open Orither on your phone first: it may not show notifications there." }
    val open = PendingIntent.getActivity(
        context, notification, screen, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    val notice = Notification.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_notification)
        .setContentTitle(title)
        .setContentText(text)
        .setContentIntent(open)
        .setAutoCancel(true)
    notifications.notifyApart(notification, notice)
    return Shown.NOTIFICATION
}
