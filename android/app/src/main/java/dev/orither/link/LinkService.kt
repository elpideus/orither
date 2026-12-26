package dev.orither.link

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.wifi.WifiManager
import android.os.IBinder
import android.util.Log
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.feature.Features
import dev.orither.feature.access.Limit
import dev.orither.feature.access.What
import dev.orither.feature.clipboard.SendClipboardActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/** Keeps the link alive whenever the app is not on screen. */
class LinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var multicast: WifiManager.MulticastLock? = null

    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = Link.networkChanged()
        override fun onLost(network: Network) = Link.networkChanged()
    }

    override fun onCreate() {
        super.onCreate()
        createChannel()
        // Android starts it again by itself after it ended the app, and may refuse it this in the
        // background all the same. `Staying` tries again once it can last.
        val refused = runCatching { goForeground(getString(R.string.link_waiting)) }.exceptionOrNull()
        if (refused != null) {
            Log.w("Orither", "the link cannot stay up: ${refused.message}")
            return stopSelf()
        }
        running = true

        // Local discovery uses multicast, which Android filters out by default.
        multicast = getSystemService(WifiManager::class.java)
            .createMulticastLock("orither")
            .apply { setReferenceCounted(false); acquire() }

        scope.launch(Dispatchers.IO) {
            bringOnline()
            getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
            // What works can change what the notice offers.
            combine(Link.peers, Features.works.now) { peers, _ -> peers }.collect { peers ->
                goForeground(connectedWords(peers.filter { it.online }.map { it.device.name }))
            }
        }
    }

    /** Coming online can fail, for one with the phone's storage full. That is worth another try and not a crash. */
    private suspend fun bringOnline() {
        var wait = RETRY_FIRST_MS
        while (true) {
            val failure = runCatching { Link.start(this) }.exceptionOrNull() ?: return
            Log.w("Orither", "the link did not start: ${failure.message}")
            delay(wait)
            wait = (wait * 2).coerceAtMost(RETRY_LAST_MS)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int) = START_STICKY

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        running = false
        multicast?.release()
        scope.cancel()
        runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network) }
        super.onDestroy()
    }

    private fun createChannel() {
        val channel = NotificationChannel(CHANNEL, getString(R.string.link_channel), NotificationManager.IMPORTANCE_MIN)
        channel.setShowBadge(false)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    private fun goForeground(status: String) {
        ServiceCompat.startForeground(this, NOTIFICATION, notification(status), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    }

    private fun notification(status: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setContentTitle(status)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentIntent(open)
            .setOngoing(true)
            .apply { if (offersClipboard()) addAction(Notification.Action.Builder(null, getString(R.string.clip_send), SendClipboardActivity.pending(this@LinkService)).build()) }
            .build()
    }

    /** Where Android keeps what is copied from Orither, a tap here sends it. */
    private fun offersClipboard() =
        Link.peers.value.any { it.online } && Limit.BY_TAP in Features.works.now.value[What.CLIPBOARD].limits

    companion object {
        private const val CHANNEL = "link"
        private const val NOTIFICATION = 1
        private const val RETRY_FIRST_MS = 2_000L
        private const val RETRY_LAST_MS = 60_000L

        /** Whether the service is up. */
        @Volatile
        var running = false
            private set

        fun start(context: Context) {
            ContextCompat.startForegroundService(context, Intent(context, LinkService::class.java))
        }
    }
}

/** Which computers are connected, by their [names], for the lasting notice: two still fit in its one line. */
internal fun Context.connectedWords(names: List<String>): String = when (names.size) {
    0 -> getString(R.string.link_waiting)
    1 -> getString(R.string.link_connected, names[0])
    2 -> getString(R.string.link_connected_two, names[0], names[1])
    else -> resources.getQuantityString(R.plurals.link_connected_more, names.size, names.size)
}
