package dev.orither.feature.whatsapp

import android.content.Context
import android.content.Intent
import android.provider.Settings
import android.provider.Telephony
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Log
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.Access
import dev.orither.feature.Feature
import dev.orither.feature.body
import dev.orither.feature.calls.Ringing
import dev.orither.feature.notifications.LISTENER
import dev.orither.feature.notifications.Shade
import dev.orither.feature.notifications.listening
import dev.orither.feature.notifications.missed
import dev.orither.feature.sms.Messages
import dev.orither.link.Link
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

private val APPS = setOf("com.whatsapp", "com.whatsapp.w4b")

@Serializable
private data class Overview(val allowed: Boolean, val chats: List<Conversation>)

/**
 * WhatsApp's recent chats, from its notifications, for the computer's home board.
 * The computer's WhatsApp page does everything else.
 */
internal class WhatsApp(private val context: Context, private val engine: EngineClient) : Feature {
    override val id = "whatsapp"
    override val access = Access.Special(
        R.string.access_whatsapp,
        R.string.access_whatsapp_about,
        R.drawable.ic_whatsapp,
        isGranted = ::listening,
        settings = { Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS) },
        grants = Access.listenerGrants(LISTENER),
    )
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val conversations = Conversations.of(context)

    init {
        scope.launch { conversations.changes.collect { Link.broadcast(id, "changed") } }
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = withContext(Dispatchers.IO) {
        when (method) {
            "chats" -> {
                // Without the notifications nothing says when a chat is read, so none counts as unread.
                val allowed = access.isGranted(context)
                body(Overview(allowed, conversations.all().map { if (allowed) it else it.copy(unread = 0) }))
            }
            "allow" -> {
                allow()
                JsonPrimitive(true)
            }
            else -> throw UnsupportedOperationException("whatsapp has no method $method")
        }
    }

    /** Sideloaded apps can't flip this switch in settings, so the engine does it when it can. */
    private suspend fun allow() {
        val done = runCatching { engine.grant(access.grants).length() == 0 }.getOrDefault(false)
        if (!done) context.startActivity(access.settings(context).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

private fun StatusBarNotification.isWhatsApp() = packageName in APPS

/**
 * Reads the phone's notifications as they come and go, for WhatsApp's feature, for
 * showing them all on a computer, and for the calls apps show in them. It keeps the
 * name it had when only WhatsApp's feature read them, because Android allows a
 * listener by its name, and a new name would take back what users allowed.
 */
class WhatsAppListener : NotificationListenerService() {
    private val conversations by lazy { Conversations.of(this) }

    /** What it was told is on the phone. Only the main thread touches it, where Android tells everything. */
    private val known = HashMap<String, StatusBarNotification>()

    override fun onListenerConnected() {
        // As the app is updated, Android can take the listener away before this runs, and refuses. It connects again.
        val active = runCatching { activeNotifications }
            .onFailure { Log.i("Orither", "the notifications cannot be read yet: ${it.message}") }
            .getOrElse { return }
            .orEmpty().toList()
        runCatching { conversations.showing(active.filter { it.isWhatsApp() }) }
        Messages.showing(this, active.filter { it.isTexting() })
        Shade.connected(this, active)
        Ringing.connected(this, active)
        known.clear()
        active.associateByTo(known) { it.key }
        bound = this
    }

    override fun onListenerDisconnected() {
        if (bound === this) bound = null
        Messages.unseen()
        Shade.disconnected(this)
        Ringing.disconnected()
    }

    override fun onNotificationPosted(posted: StatusBarNotification) {
        known[posted.key] = posted
        if (posted.isWhatsApp()) runCatching { conversations.record(posted) }
        if (posted.isTexting()) Messages.posted(posted)
        Shade.take(this, posted, announce = true)
        Ringing.posted(this, posted)
    }

    override fun onNotificationRemoved(removed: StatusBarNotification, ranking: RankingMap?, reason: Int) {
        known.remove(removed.key)
        if (removed.isWhatsApp()) runCatching { conversations.seen(removed) }
        Messages.removed(removed.key, reason)
        Shade.removed(removed.key)
        Ringing.removed(removed.key)
    }

    /** Makes up for what Android did not tell, by what is on the phone. False where Android gives this listener no answer. */
    private fun look(): Boolean {
        val there = runCatching { activeNotifications }.getOrNull()?.associateBy { it.key } ?: return false
        val missed = missed(known.mapValues { it.value.postTime }, there.mapValues { it.value.postTime }, System.currentTimeMillis())
        missed.gone.mapNotNull(known::get).forEach { onNotificationRemoved(it, null, REASON_CANCEL) }
        missed.came.mapNotNull(there::get).forEach(::onNotificationPosted)
        if (missed.gone.isNotEmpty() || missed.came.isNotEmpty()) {
            Log.i("Orither", "Android had not told of ${missed.gone.size} notifications that went and ${missed.came.size} that came")
        }
        return true
    }

    companion object {
        @Volatile private var bound: WhatsAppListener? = null

        /** Has the listener look for itself, on the main thread. False where there is none that Android answers. */
        fun look(): Boolean = bound?.look() ?: false
    }

    /** From the phone's SMS app, whose notification is how a new text shows itself to an app without SMS access. */
    private fun StatusBarNotification.isTexting() = packageName == Telephony.Sms.getDefaultSmsPackage(this@WhatsAppListener)
}
