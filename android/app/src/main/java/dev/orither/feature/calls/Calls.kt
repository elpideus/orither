package dev.orither.feature.calls

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.os.PowerManager
import android.util.Log
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.Access
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.access.CALL_PERMISSIONS
import dev.orither.feature.access.What
import dev.orither.feature.body
import dev.orither.feature.openOnPhone
import dev.orither.feature.text
import dev.orither.feature.textOrNull
import dev.orither.link.Link
import dev.orither.link.LinkStream
import dev.orither.link.Peer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

private const val ID = "calls"
/** How long a call that ended stays listed, so that a computer can show it ending. */
private const val ENDED_SHOWN_MS = 3_000L
private const val CONTACTS_SHOWN = 500
private const val RECENTS_SHOWN = 100
/** The engine starts this to act on an app's call, see [CallActivity]. */
internal const val PICTURE_SIZE = 128
internal const val RINGING = "ringing"
internal const val ACTIVE = "active"
internal const val ENDED = "ended"

/** What a computer may do about a call. */
private const val LOG_TAG = "Orither"

@Serializable
internal data class Can(val answer: Boolean = false, val decline: Boolean = false, val hangup: Boolean = false)

/** A call as a computer shows it, whether the mobile network's or an app's. */
@Serializable
internal data class Call(
    val id: String,
    /** `cellular` or `app`. */
    val source: String,
    val app: String,
    val appLabel: String,
    val name: String,
    val number: String?,
    val picture: Boolean,
    val video: Boolean,
    val state: String,
    /** When the call took its [state]. */
    val since: Long,
    val can: Can,
)

@Serializable
private data class Listed(val calls: List<Call>, val sound: SoundAt)

/** A SIM a call can go out on, by its phone account's id. */
@Serializable
internal data class Sim(val id: String, val label: String)

@Serializable
internal data class Sims(
    val sims: List<Sim>,
    val preferred: String?,
    /** As "IT": numbers without a country's code are this one's. */
    val country: String?,
)

/** The three things a computer can do to a call. */
internal enum class Act { ANSWER, DECLINE, HANG_UP }

/**
 * Every call on the phone, from the mobile network and from apps, as computers see
 * them, and which of the computers has their [sound]. Each source tells what it has now,
 * and a call it no longer has stays a few seconds as ended.
 */
internal object Board {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val live = LinkedHashMap<String, Call>()
    private val ended = LinkedHashMap<String, Call>()
    val sound = CallSound()

    @Synchronized
    fun all(): List<Call> = (live.values + ended.values).sortedBy(Call::since)

    @Synchronized
    fun find(id: String): Call? = live[id]

    /** Takes what [source] has now, ending the calls it had before and has no more. */
    @Synchronized
    fun show(source: String, calls: List<Call>) {
        val now = System.currentTimeMillis()
        val before = live.isNotEmpty()
        var changed = false
        val gone = live.values.filter { it.source == source && calls.none { call -> call.id == it.id } }
        for (call in gone) {
            live.remove(call.id)
            ended[call.id] = call.copy(state = ENDED, since = now, can = Can())
            scope.launch {
                delay(ENDED_SHOWN_MS)
                forget(call.id)
            }
            changed = true
        }
        for (call in calls) {
            if (live.put(call.id, call) != call) changed = true
        }
        if (live.isEmpty()) sound.end() else if (!before) sound.begin()
        if (changed) announce()
    }

    @Synchronized
    private fun forget(id: String) {
        if (ended.remove(id) != null) announce()
    }

    /** Tells each computer, and each where the sound is as it sees it. */
    fun announce() = Link.peers.value.filter(Peer::online).forEach { peer ->
        runCatching { Link.notify(peer.id, ID, "changed", listed(peer.id)) }
    }

    fun listed(peer: String): JsonElement = body(Listed(all(), sound.at(peer)))
}

/**
 * Calls on the computer: those of the mobile network through Android's telephony,
 * and any app's through its call notification. Their sound reaches the computer over
 * the link ([carryAudio]), or, as a fallback, because the computer is the phone's
 * Bluetooth headset.
 */
internal class Calls(private val context: Context, private val engine: EngineClient) : Feature {
    override val id = ID
    override val access = Access.Permissions(
        R.string.access_calls,
        R.string.access_calls_about,
        R.drawable.ic_phone,
        CALL_PERMISSIONS,
    )
    private val contacts = Contacts(context)
    private val cellular = Cellular(context, contacts)
    private val mute = CallMute(PhoneMicrophone(context))

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val mayRead = MutableStateFlow(contacts.mayRead())

    init {
        cellular.start()
        scope.launch {
            val listened = Link.peers.map { all -> all.any(Peer::online) }
            combine(listened, mayRead) { someone, may -> someone && may }.distinctUntilChanged().collectLatest { watched ->
                if (watched) contacts.changes().tellNowAndThen { Link.broadcast(ID, "contacts-changed") }
            }
        }
    }

    override fun allowed() {
        cellular.start()
        mayRead.value = contacts.mayRead()
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = withContext(Dispatchers.IO) {
        when (method) {
            "list" -> {
                // The phone may have slept until this computer came.
                Ringing.look()
                Board.listed(peer)
            }
            "sound" -> {
                Board.sound.choose(peer.takeIf { body.text("to") == "computer" })
                Board.announce()
                JsonPrimitive(true)
            }
            "answer" -> {
                Board.sound.actedAt(peer)
                act(body.text("id"), Act.ANSWER)
            }
            "decline" -> act(body.text("id"), Act.DECLINE)
            "hangup" -> act(body.text("id"), Act.HANG_UP)
            "sims" -> body(cellular.sims())
            "dial" -> {
                Board.sound.actedAt(peer)
                cellular.dial(body.text("number"), body.textOrNull("sim"))
                JsonPrimitive(true)
            }
            "contacts" -> body(contacts.find(body.textOrNull("query"), body.limit() ?: CONTACTS_SHOWN))
            "place" -> {
                Board.sound.actedAt(peer)
                place(body.jsonObject.getValue("data").jsonPrimitive.long)
                JsonPrimitive(true)
            }
            "recents" -> body(contacts.recents(body.limit() ?: RECENTS_SHOWN))
            else -> throw UnsupportedOperationException("calls has no method $method")
        }
    }

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        if (method == "audio") return carryAudio(body.text("id"), stream, peer)
        val picture = withContext(Dispatchers.IO) {
            when (method) {
                "picture" -> picture(body.text("id"))
                "contact-picture" -> contacts.picture(body.jsonObject.getValue("id").jsonPrimitive.long)
                else -> null
            }
        }
        if (picture == null) return stream.close()
        stream.send { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /**
     * Joins a computer's stream to the call's sound, which the engine takes from the
     * modem for a phone call and from the app for an app's call. The sound flows both
     * ways until either end closes, or another computer gets it.
     */
    private suspend fun carryAudio(id: String, stream: LinkStream, peer: String) {
        val call = Board.all().firstOrNull { it.id == id }
        if (call == null || Board.sound.at(peer) != SoundAt.HERE) return stream.close()
        val uid = if (call.source == "cellular") {
            null
        } else {
            runCatching { context.packageManager.getApplicationInfo(call.app, 0).uid }.getOrNull() ?: return stream.close()
        }
        runCatching { engine.callAudio(uid) }
            .onSuccess {
                Log.i(LOG_TAG, "call sound for ${call.source} call started")
                // An app's call hears the computer in place of the microphone as it is.
                if (uid == null) mute.begin()
                try {
                    stream.attach(it)
                    Board.sound.give(peer, Board::announce, stream::isOpen)
                } finally {
                    if (uid == null) mute.end()
                    stream.close()
                }
            }
            .onFailure {
                Log.w(LOG_TAG, "call sound for ${call.source} call: ${it.message}")
                stream.close()
            }
    }

    private fun picture(id: String): Bitmap? =
        if (Cellular.owns(id)) cellular.picture(id) else Ringing.picture(context, id)

    private suspend fun act(id: String, act: Act): JsonElement {
        if (Cellular.owns(id)) cellular.act(id, act) else actOnApp(id, act)
        return JsonPrimitive(true)
    }

    /**
     * Sends the app's own answer, decline or hang-up, as a tap on its notification
     * would. Answering often opens the app's call screen, which Android only lets an
     * app on the screen do, so while the screen is on [CallActivity] sends it from there. With the screen off nothing would show it, and the
     * intent goes straight out.
     */
    private suspend fun actOnApp(id: String, act: Act) {
        val target = checkNotNull(Ringing.intent(id, act)) { "This call can't do that now" }
        val awake = context.getSystemService(PowerManager::class.java).isInteractive
        val opener = Intent(context, CallActivity::class.java).putExtra(EXTRA_CALL, id).putExtra(EXTRA_ACT, act.name)
        if (awake && openOnPhone(context, engine, opener)) return
        check(lend(target, context)) { "The app didn't take it" }
    }

    /** Starts an app's call to a contact, as tapping it in the contact would. */
    private suspend fun place(data: Long) {
        val (uri, mime) = checkNotNull(contacts.callAction(data)) { "That contact can't be called this way" }
        val call = Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime)
        check(openOnPhone(context, engine, call)) { Features.works.why(What.APPS, "start an app's call from your computer") }
    }
}

private fun JsonElement.limit(): Int? = jsonObject["limit"]?.jsonPrimitive?.intOrNull?.takeIf { it > 0 }
