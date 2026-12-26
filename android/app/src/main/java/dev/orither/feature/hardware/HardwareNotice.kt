package dev.orither.feature.hardware

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.feature.Features
import dev.orither.feature.access.What
import dev.orither.feature.cancelApart
import dev.orither.feature.notifyApart
import dev.orither.link.Link
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

private const val CHANNEL = "capture"
private const val IN_USE = 15
private const val STOPPED = 16
private const val ACTION_STOP = "dev.orither.hardware.STOP"
private const val ACTION_AGAIN = "dev.orither.hardware.AGAIN"

/**
 * Says on the phone which computer sees its screen or uses its microphone or camera, for as long as it
 * does, with a way to end it. Android's own dot names no computer, and before Android 12 there is none.
 */
internal class HardwareNotice(private val context: Context, private val stops: HardwareStops) {
    private val notifications = context.getSystemService(NotificationManager::class.java)

    /** Shows what the engine lends, by computer. What the app lends itself has the notice of [HardwareService] or [CaptureService]. */
    fun follow(lent: Flow<Map<String, Set<What>>>, scope: CoroutineScope) = scope.launch {
        // Those of an app that was killed have nobody else to take them away.
        var shown = notifications.activeNotifications.filter { it.id == IN_USE }.mapNotNullTo(HashSet()) { it.tag }.toSet()
        lent.distinctUntilChanged().collect { used ->
            (shown - used.keys).forEach { notifications.cancelApart(IN_USE, it) }
            used.forEach { (peer, what) ->
                runCatching { notifications.notifyApart(IN_USE, inUse(context, mapOf(peer to what)), peer) }
            }
            shown = used.keys
        }
    }

    /** Says what [peer] cannot use now, and lets the person allow it again. Swiping it away changes nothing. */
    fun showStopped(peer: String) {
        val stopped = stops.now.value.filterTo(HashSet()) { it.peer == peer }
        val what = stopped.mapTo(HashSet()) { it.what }
        if (what.isEmpty()) return notifications.cancelApart(STOPPED, peer)
        val text = context.getString(R.string.hardware_stopped_about)
        val notice = builder(context)
            .setContentTitle(context.getString(title(what, R.string.hardware_stopped_microphone, R.string.hardware_stopped_camera, R.string.hardware_stopped_both), name(peer)))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .addAction(action(context, R.string.hardware_again, ACTION_AGAIN, stopped))
        runCatching { notifications.notifyApart(STOPPED, notice, peer) }
    }

    companion object {
        /** The notice of what the computers use now, each with what it uses. "Stop" is for all it names. */
        fun inUse(context: Context, used: Map<String, Set<What>>): Notification.Builder {
            val (title, also) = words(used.values.flatten().toSet())
            return builder(context).setOngoing(true)
                .setContentTitle(used.keys.singleOrNull()?.let { context.getString(title, name(it)) } ?: context.getString(R.string.hardware_many))
                .setContentText(also?.let(context::getString))
                .addAction(action(context, R.string.capture_stop, ACTION_STOP, used.flatMapTo(HashSet()) { (peer, all) -> all.map { Stop(peer, it) } }))
        }

        /** What it says of a computer that uses [what], and in a line of its own what else, since too long a title ends in dots. */
        internal fun words(what: Set<What>): Pair<Int, Int?> {
            val others = what - What.SCREEN
            return when {
                others == what -> title(what, R.string.hardware_microphone, R.string.hardware_camera, R.string.hardware_both) to null
                others.isEmpty() -> R.string.hardware_screen to null
                else -> R.string.hardware_screen to title(others, R.string.hardware_also_microphone, R.string.hardware_also_camera, R.string.hardware_also_both)
            }
        }

        private fun title(what: Set<What>, microphone: Int, camera: Int, both: Int) = when {
            what.size > 1 -> both
            What.CAMERA in what -> camera
            else -> microphone
        }

        private fun name(peer: String) = Link.peers.value.find { it.id == peer }?.device?.name ?: "Orither"

        private fun builder(context: Context): Notification.Builder {
            val channel = NotificationChannel(CHANNEL, context.getString(R.string.capture_channel), NotificationManager.IMPORTANCE_LOW)
            channel.setShowBadge(false)
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            return Notification.Builder(context, CHANNEL).setSmallIcon(R.drawable.ic_notification).setContentIntent(open)
        }

        private fun action(context: Context, title: Int, action: String, about: Set<Stop>): Notification.Action {
            // As the identifier, since Android takes two intents that differ only in their extras for one.
            val intent = Intent(context, HardwareReceiver::class.java).setAction(action).setIdentifier(about.map(Stop::toString).sorted().joinToString("\n"))
            val tap = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
            return Notification.Action.Builder(null, context.getString(title), tap).build()
        }
    }
}

/** "Stop" and "Allow again" on [HardwareNotice]. */
class HardwareReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val about = intent.identifier.orEmpty().lines().mapNotNullTo(HashSet(), Stop::of)
        when (intent.action) {
            ACTION_STOP -> Features.hardware.stop(about)
            ACTION_AGAIN -> Features.hardware.allow { it in about }
        }
    }
}
