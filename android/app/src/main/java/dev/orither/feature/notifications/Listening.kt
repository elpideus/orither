package dev.orither.feature.notifications

import android.content.ComponentName
import android.content.Context
import android.os.SystemClock
import android.service.notification.NotificationListenerService
import android.util.Log
import dev.orither.engine.EngineClient
import dev.orither.feature.Access
import dev.orither.feature.whatsapp.WhatsAppListener
import dev.orither.link.Link
import dev.orither.link.Peer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val LOOKS_EVERY_MS = 5 * 60_000L
/** The listener may only just be on its way, as when the app starts. */
private const val PATIENCE = 4
private const val PATIENCE_MS = 10_000L
private const val RENEWS_EVERY_MS = 30 * 60_000L
/** One this new is still on its way to the listener. */
private const val ON_ITS_WAY_MS = 10_000L
/** One older than this calls for no attention any more. */
private const val LATE_MS = 10 * 60_000L

/** What the listener was never told: the keys of notifications that went, and of those that came or changed. */
internal data class Missed(val gone: Set<String>, val came: Set<String>)

/** Compares what the listener knows with what is on the phone, both as keys with the time of each one's last posting. */
internal fun missed(known: Map<String, Long>, there: Map<String, Long>, now: Long) = Missed(
    gone = known.keys - there.keys,
    came = there.filter { (key, posted) -> known[key] != posted && now - posted >= ON_ITS_WAY_MS }.keys,
)

/** Whether it is too late to call attention to a notification from [posted]. */
internal fun isLate(posted: Long, now: Long) = now - posted > LATE_MS

/**
 * Keeps what Orither knows of the phone's notifications true. Android tells the listener what comes
 * and goes. But a phone that puts apps to sleep can keep that from it, or take the listener away,
 * without a word, and then a call that ended long ago would show for ever, and nothing new would.
 * So whenever a computer comes, and every few minutes while one is there, the listener looks for
 * itself. Where Android no longer answers it, Orither has it bound anew.
 */
internal class Listening(private val context: Context, private val engine: EngineClient) {
    private var renewed: Long? = null

    fun start(scope: CoroutineScope) = scope.launch {
        Link.peers.map { all -> all.filter(Peer::online).map(Peer::id).toSet() }.distinctUntilChanged().collectLatest { online ->
            while (online.isNotEmpty()) {
                if (listening(context) && !answers()) renew()
                delay(LOOKS_EVERY_MS)
            }
        }
    }

    private suspend fun answers(): Boolean {
        repeat(PATIENCE) { turn ->
            if (turn > 0) delay(PATIENCE_MS)
            if (withContext(Dispatchers.Main) { WhatsAppListener.look() }) return true
        }
        return false
    }

    /** Android binds a listener again only where it let go of it by the book, so otherwise the engine takes the right away and gives it back. */
    private suspend fun renew() {
        val now = SystemClock.elapsedRealtime()
        if (renewed?.let { now - it < RENEWS_EVERY_MS } == true) return
        renewed = now
        Log.w("Orither", "Android no longer tells Orither of notifications: asking for them anew")
        runCatching { NotificationListenerService.requestRebind(ComponentName(context, WhatsAppListener::class.java)) }
        delay(PATIENCE_MS)
        if (withContext(Dispatchers.Main) { WhatsAppListener.look() }) return
        // A computer that leaves meanwhile must not end this halfway.
        withContext(NonCancellable) {
            val give = Access.listenerGrants(LISTENER)
            val asked = runCatching { engine.grant(listOf(listOf("cmd", "notification", "disallow_listener", LISTENER)) + give) }
            // Without the engine nothing was taken away. Where only the giving failed, it is asked for again.
            if (asked.isSuccess && !listening(context)) runCatching { engine.grant(give) }
            asked.onFailure {
                // The engine may come a moment after the computer, so the next look tries again.
                renewed = null
                Log.w("Orither", "the notifications stay away for now: ${it.message}")
            }
        }
    }
}
