package dev.orither.feature.setup

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.feature.cancelApart
import dev.orither.feature.notifyApart
import dev.orither.link.Link
import dev.orither.link.Peer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeout

private const val CHANNEL = "linked"
private const val NOTIFICATION = 11
private const val EXTRA_PEER = "peer"

/** Half of what Android gives a receiver that nobody waits for on the screen. */
private const val UNLINKS_WITHIN_MS = 30_000L

/** Tells the person which computer was just linked over a cable, since the phone asked nothing, with a way to undo it. */
internal object LinkedNotice {
    fun show(context: Context, peer: Peer) {
        val notifications = context.getSystemService(NotificationManager::class.java)
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.linked_channel), NotificationManager.IMPORTANCE_HIGH),
        )
        val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val undo = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, UnlinkReceiver::class.java).putExtra(EXTRA_PEER, peer.id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val text = context.getString(R.string.linked_text)
        val notice = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.linked_title, peer.device.name))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .addAction(Notification.Action.Builder(null, context.getString(R.string.unlink), undo).build())
        // The app says it itself while it is in front. Then the notice only waits in the list, with its "Unlink".
        if (MainActivity.inFront) notice.setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
        runCatching { notifications.notifyApart(NOTIFICATION, notice) }
    }

    /** Unlinks [peer]. The notice stays when that failed, to be tapped again. */
    suspend fun undo(context: Context, peer: String) {
        runCatching { withTimeout(UNLINKS_WITHIN_MS) { Link.unpair(peer) } }
            .onSuccess { context.getSystemService(NotificationManager::class.java).cancelApart(NOTIFICATION) }
            .onFailure { Log.w("Orither", "unlinking from the notice: ${it.message}") }
    }
}

/** "Unlink" on [LinkedNotice]. The tap may be what starts the app, and then the link with it. */
class UnlinkReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val peer = intent.getStringExtra(EXTRA_PEER) ?: return
        val waiting = goAsync()
        Staying.up(context)
        CoroutineScope(Dispatchers.IO).launch {
            LinkedNotice.undo(context, peer)
            waiting.finish()
        }
    }
}
