package dev.orither.feature.sms

import android.content.Context
import android.os.Build
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.telephony.PhoneNumberUtils
import android.telephony.TelephonyManager
import android.util.Log
import dev.orither.engine.EngineClient
import dev.orither.engine.EngineGone
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.access.State
import dev.orither.feature.access.What
import dev.orither.feature.text
import dev.orither.link.Link
import dev.orither.link.Peer
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.json.JSONArray
import org.json.JSONObject

private const val TAG = "Orither"
private const val GONE = "Your phone lets Orither answer a text only while its notification is there. Answer this one on the phone."
private const val UNCLEAR = "Answer this one on your phone: its notification doesn’t say which number it is from."
private const val CHANGED = "This conversation changed on your phone meanwhile. Answer this one on the phone."

/** How often to look for new texts anyway, for a phone whose SMS app posts no notification Orither sees. */
private const val CHECK_EVERY_MS = 30_000L

/** How the person puts a notification away, here or on a computer. The SMS app itself takes one away once its text is read. */
private val PUT_AWAY = setOf(
    NotificationListenerService.REASON_CANCEL,
    NotificationListenerService.REASON_CANCEL_ALL,
    NotificationListenerService.REASON_GROUP_SUMMARY_CANCELED,
    NotificationListenerService.REASON_LISTENER_CANCEL,
    NotificationListenerService.REASON_LISTENER_CANCEL_ALL,
)
private const val SETTLE_AFTER_MS = 300L

/** The [newest] text that a notification shows, and when that was [posted], which another text changes. */
private class Showing(val newest: Newest, val posted: Long)

/** The SMS app posts its notification as it stores the text, so the check waits a moment, and once more if it finds none. */
private val LOOK_AFTER_MS = listOf(1_500L, 5_000L)

/**
 * The phone's text messages. The app asks for no SMS access: Play Protect blocks any app from
 * outside Google Play that does, so the engine reads them with the shell user's rights. Android
 * tells the engine nothing when a text arrives, so the app asks it for new ones when the phone's SMS
 * app posts a notification, and every half minute besides. Without the engine there are only the
 * texts that those notifications show. Answering goes through them too, with or without it, also after
 * they went because the person read them on a computer.
 */
internal class Messages(private val context: Context, private val engine: EngineClient) : Feature {
    override val id = "sms"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** One notification after the other. */
    private val taking = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))
    private val connected = mutableSetOf<String>()
    private var checking: Job? = null
    private val lock = Mutex()

    private val new = NewTexts(object : TextStore {
        override suspend fun isOpen() = engine.isRunning()

        override suspend fun newest() = engine.newestText()

        override suspend fun since(id: Long): Since = engine.textsSince(id).let { since ->
            val (texts, unread) = since.getJSONArray("texts") to since.getJSONArray("unread")
            Since(
                List(texts.length(), texts::getJSONObject).associate { it.getLong("id") to StoredText(it.getString("address"), it.getString("body")) },
                List(unread.length(), unread::getLong).toSet(),
            )
        }

        override suspend fun conversations() = storedIn(engine.textThreads())
    })
    private val arrived = Arrived()
    private val people = AddressBook(context)
    private val seen = Seen(context.filesDir.resolve("texts-seen.json"))

    /** What each notification of the SMS app shows, by its key. */
    private val showing = HashMap<String, Showing>()
    private var settling: Job? = null

    /** The keys of the notifications that Android lets Orither answer. */
    private val answerable: MutableSet<String> = ConcurrentHashMap.newKeySet()
    private val kept = KeptWays<Way>()

    /** Knows what is in the notification shade at this moment. */
    @Volatile private var listener: NotificationListenerService? = null

    init {
        current = this
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement {
        val rows = when (method) {
            "threads" -> threads()
            "messages" -> messages(body.text("thread"))
            "read" -> {
                read(body.text("thread"), body.jsonObject.getValue("until").jsonPrimitive.long)
                return JsonPrimitive(true)
            }
            "reply" -> return JsonPrimitive(answer(body.text("address"), body.jsonObject["thread"]?.jsonPrimitive?.contentOrNull, body.text("text")))
            else -> throw UnsupportedOperationException("sms has no method $method")
        }
        return Json.parseToJsonElement(rows.toString())
    }

    private suspend fun threads(): JSONArray {
        val rows = fromEngine { engine.textThreads() }
        val stored = rows?.let(::storedIn)
        stored?.let { seen.settle(it, ::isSame) }
        val certain = stored?.let { arrived.targetsIn(it, people) }.orEmpty()
        return described(rows ?: JSONArray(arrived.all.map(::row)), stored != null, certain)
    }

    /** Adds to each conversation whether `reply` can answer it now, and why not where that is not plain to see. */
    private fun described(rows: JSONArray, isStored: Boolean, certain: Map<String, Target.One>): JSONArray {
        val names = HashMap<String, String?>()
        for (index in 0 until rows.length()) {
            val thread = rows.getJSONObject(index)
            val address = thread.getString("address")
            val id = thread.get("id").toString()
            val name = names.getOrPut(address) { contactName(address) }
            if (isStored) {
                val unread = thread.getJSONArray("unread")
                thread.put("name", name ?: JSONObject.NULL).put("unread", seen.unseen(id, List(unread.length(), unread::getLong)))
            }
            thread.remove("heard")
            // A group in Android's store has only the last writer's number.
            val isGroup = thread.remove("group") == true
            val target = target(address, id, certain)
            val isKept = target == Target.None && kept.of(id, address) != null
            thread.put("reply", !isGroup && (isKept || (target is Target.One && target.key in answerable)))
            val isUnclear = target == Target.Several || target == Target.Changed ||
                (target == Target.None && !isKept && arrived.isUnclear(name ?: address, certain.values))
            if (!isGroup && isUnclear) thread.put("why", "number")
        }
        return rows
    }

    /** Which conversation an answer to [thread] goes to, [certain] being those that only Android's store tells. */
    private fun target(address: String, thread: String?, certain: Map<String, Target.One>): Target =
        arrived.target(address, thread, ::isSame).let { if (it == Target.None) certain[thread] ?: it else it }

    private fun storedIn(threads: JSONArray): List<Stored> = List(threads.length()) { index ->
        val thread = threads.getJSONObject(index)
        val heard = thread.optJSONObject("heard")?.let { Line(it.getString("text"), it.getLong("date"), incoming = true) }
        Stored(thread.get("id").toString(), thread.getString("address"), thread.optBoolean("group"), heard)
    }

    private suspend fun messages(thread: String): JSONArray {
        if (!thread.startsWith(ARRIVED)) {
            return fromEngine { engine.texts(thread.toInt()) } ?: error(Features.helper.missing("read your older texts"))
        }
        return JSONArray(arrived[thread]?.lines.orEmpty().mapIndexed { index, line ->
            JSONObject().put("id", "${line.time}-$index").put("body", line.text).put("date", line.time).put("incoming", line.incoming)
        })
    }

    /** What the engine reads, or null while it does not run and Orither may show the texts that arrive. */
    private suspend fun <T> fromEngine(read: suspend () -> T): T? = try {
        read()
    } catch (gone: EngineGone) {
        val works = Features.works.look()[What.MESSAGES]
        check(works.state != State.OFF) { Features.works.why(What.MESSAGES, "read your texts") }
        null
    }

    private fun row(chat: Chat): JSONObject {
        val newest = chat.lines.last()
        return JSONObject().put("id", chat.id).whose(chat)
            .put("snippet", newest.text).put("date", newest.time).put("unread", arrived.waiting(chat.id))
    }

    /** Whose [chat] is, for a computer: without a number in the notification, the only one that the contact has. */
    private fun JSONObject.whose(chat: Chat): JSONObject =
        put("address", chat.listed ?: chat.address).put("name", chat.name ?: chat.address.takeIf { chat.listed != null } ?: JSONObject.NULL)

    private fun isSame(one: String, other: String): Boolean {
        if (one == other) return true
        val numbers = listOf(one, other).map(PhoneNumberUtils::normalizeNumber)
        if (numbers.any { it.length < 3 }) return false
        if (numbers[0] == numbers[1]) return true
        val country = context.getSystemService(TelephonyManager::class.java).networkCountryIso.orEmpty()
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && country.isNotEmpty() &&
            PhoneNumberUtils.areSamePhoneNumber(numbers[0], numbers[1], country)
    }

    /**
     * The person had [thread] before them on a computer up to its text of [until], so it is no longer unread
     * anywhere. The SMS app hears of it through its notification, as from a watch, which is the only way to tell
     * it, and may tell the other side in turn. Where that notification has more than the person saw, it stays.
     */
    private suspend fun read(thread: String, until: Long) = withContext(taking.coroutineContext.minusKey(Job)) {
        val isStored = !thread.startsWith(ARRIVED)
        val stored = if (isStored) fromEngine { engine.textThreads() }?.let(::storedIn).orEmpty() else emptyList()
        val isNews = if (isStored) seen.saw(thread, until) else arrived.saw(thread, until)
        val its = showing.filter { (key, showing) ->
            val newest = showing.newest
            if (!isStored) return@filter arrived.idOf(key) == thread && newest.time <= until
            val one = newest.among(stored, ::isSame)?.takeIf { it.id == thread } ?: return@filter false
            newest.timeIn(one) <= until
        }.keys
        val address = if (isStored) stored.find { it.id == thread && !it.isGroup }?.address else arrived[thread]?.let { it.listed ?: it.address }
        val target = address?.let { target(it, thread, arrived.targetsIn(stored, people)) } as? Target.One
        for (key in its) {
            val way = markRead(key) ?: continue
            if (key == target?.key) kept.keep(thread, Kept(address, target.chat.id, way))
        }
        if (isNews) Link.broadcast(id, "changed")
    }

    /** Marks what the notification with [key] shows as read, which takes it away, and returns how it was answered. */
    private fun markRead(key: String): Way? {
        val listener = listener ?: return null
        val posted = runCatching { listener.getActiveNotifications(arrayOf(key)) }.getOrNull()?.firstOrNull() ?: return null
        // One more text came this very moment. Android may hide now what it did not at first.
        if (posted.postTime != showing.remove(key)?.posted) return null
        runCatching { markReadIn(posted)?.send() }.onFailure { Log.i(TAG, "marking a text as read: ${it.message}") }
        runCatching { listener.cancelNotification(key) }
        return wayIn(posted)
    }

    /**
     * The person put the notification with [key] away, which clears it here and on every computer. It is not
     * reading: the SMS app is not told, as the other side of an RCS chat would get a read receipt.
     */
    private fun putAway(key: String) {
        val newest = showing.remove(key)?.newest ?: return
        arrived.idOf(key)?.let { arrived.saw(it, newest.time) }
        seen.putAway(newest)
        // Many can go at once.
        settling?.cancel()
        settling = scope.launch {
            delay(SETTLE_AFTER_MS)
            if (engine.isRunning()) runCatching { seen.settle(storedIn(engine.textThreads()), ::isSame) }
            Link.broadcast(id, "changed")
        }
    }

    /**
     * Answers the conversation with [address] as the person would on its notification, so the SMS
     * app sends it. [thread] is its id as the computer showed it. The notification is read anew,
     * because it may have gone on to someone else's text meanwhile.
     */
    private suspend fun answer(address: String, thread: String?, text: String): Boolean {
        require(text.isNotBlank()) { "There is nothing to send." }
        // After every notification that came before.
        return withContext(taking.coroutineContext.minusKey(Job)) {
            val found = arrived.target(address, thread, ::isSame)
            // Without a number in any notification, only what Android stored tells whose they are.
            val stored = if (found == Target.None && thread?.startsWith(ARRIVED) == false) fromEngine { engine.textThreads() }?.let(::storedIn).orEmpty() else emptyList()
            val certain = arrived.targetsIn(stored, people)
            val shown = certain[thread]?.takeIf { one -> stored.any { it.id == one.stored && isSame(it.address, address) } }
            if (found == Target.None && shown == null) kept.of(thread, address)?.let { (_, chat, way) ->
                // It may lead elsewhere since this very moment.
                check(listener?.activeNotifications.orEmpty().none { wayIn(it) == way }) { CHANGED }
                runCatching { way.reply(context, text) }.onFailure { Log.i(TAG, "answering a text: ${it.message}") }.getOrElse { error(GONE) }
                arrived.sent(chat, text, System.currentTimeMillis())
                return@withContext true
            }
            val target = when (found) {
                is Target.One -> found
                Target.None -> shown ?: error(if (arrived.isUnclear(contactName(address) ?: address, certain.values)) UNCLEAR else GONE)
                Target.Several -> error("Two conversations have this name. Answer this one on the phone.")
                Target.Changed -> error(CHANGED)
            }
            val now = runCatching { listener?.getActiveNotifications(arrayOf(target.key)) }.getOrNull()?.firstOrNull()
            val way = now?.let(::wayIn) ?: error(GONE)
            val chat = chatIn(now, people)
            check(chat != null && arrived.isStill(target, chat, stored, people)) { if (target.stored != null && chat?.person == null) UNCLEAR else CHANGED }
            way.reply(context, text)
            arrived.sent(target.chat.id, text, System.currentTimeMillis())
            true
        }
    }

    /** Takes in the SMS app's notifications, and tells computers of the new texts in them where the engine cannot. */
    private suspend fun take(posted: StatusBarNotification, announce: Boolean) {
        val newest = newestIn(posted, people)
        if (newest != null) showing[posted.key] = Showing(newest, posted.postTime) else showing -= posted.key
        val way = wayIn(posted)?.also(kept::shown)
        val chat = chatIn(posted, people) ?: return noConversation(posted.key)
        if (way != null) answerable += posted.key else answerable -= posted.key
        val new = arrived.take(posted.key, chat)
        if (!announce || engine.isRunning()) return
        for (line in new) {
            val text = JSONObject().whose(chat).put("body", line.text)
            Link.broadcast(id, "received", Json.parseToJsonElement(text.toString()))
        }
    }

    private fun gone(key: String) {
        showing -= key
        noConversation(key)
    }

    /** The notification with [key] says of no conversation that can be answered. */
    private fun noConversation(key: String) {
        arrived.gone(key)
        answerable -= key
    }

    override fun connected(peer: Peer) {
        synchronized(connected) {
            connected += peer.id
            if (checking?.isActive == true) return
            checking = scope.launch {
                while (isActive) {
                    check()
                    delay(CHECK_EVERY_MS)
                }
            }
        }
    }

    override fun disconnected(peer: String) {
        synchronized(connected) {
            connected -= peer
            if (connected.isEmpty()) checking?.cancel()
        }
    }

    /** Tells every connected computer about the texts that came or were read since the last check, and returns whether any came. */
    private suspend fun check(): Boolean = lock.withLock {
        runCatching {
            val news = new.look(System.currentTimeMillis())
            for (text in news.new) {
                val row = JSONObject().put("address", text.address).put("body", text.text).put("name", contactName(text.address) ?: JSONObject.NULL)
                Link.broadcast(id, "received", Json.parseToJsonElement(row.toString()))
            }
            if (news.wereRead) Link.broadcast(id, "changed")
            news.new.isNotEmpty()
        }.onFailure { Log.i(TAG, "checking for texts: ${it.message}") }.getOrDefault(false)
    }

    /** Looks for new texts because the SMS app's notification changed, whatever that says: Android hides sign-in codes there. */
    private fun soon() {
        if (synchronized(connected) { connected.isEmpty() }) return
        scope.launch {
            for (wait in LOOK_AFTER_MS) {
                delay(wait)
                if (check()) break
            }
        }
    }

    /** The contact's name for [address], when the app may read contacts and the phone has one. */
    private fun contactName(address: String): String? = people.of(address).firstOrNull()?.name

    companion object {
        @Volatile private var current: Messages? = null

        /** [listener] sees notifications from now on, and [active] of the SMS app were there before. */
        fun showing(listener: NotificationListenerService, active: List<StatusBarNotification>) = current?.run {
            this.listener = listener
            // One of them may have come while Orither saw none.
            if (active.isNotEmpty()) soon()
            taking.launch {
                // What went while Orither saw none.
                (showing.keys - active.map { it.key }.toSet()).forEach(::putAway)
                arrived.noneShown()
                answerable.clear()
                active.forEach { take(it, announce = false) }
            }
        }

        /** Orither sees no notifications now, so it cannot tell whose they are. */
        fun unseen() = current?.run {
            listener = null
            taking.launch {
                arrived.noneShown()
                answerable.clear()
                kept.clear()
            }
        }

        /** The phone's SMS app posted a notification, which is how a new text shows itself. */
        fun posted(posted: StatusBarNotification) = current?.run {
            soon()
            taking.launch { take(posted, announce = true) }
        }

        /** The notification with [key] is gone, for the [reason] Android gives. */
        fun removed(key: String, reason: Int) = current?.run {
            taking.launch {
                if (reason in PUT_AWAY) putAway(key)
                gone(key)
            }
        }
    }
}
