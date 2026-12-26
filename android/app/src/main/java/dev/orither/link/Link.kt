package dev.orither.link

import android.content.Context
import android.os.ParcelFileDescriptor
import android.util.Log
import dev.orither.CleanStart
import dev.orither.feature.Features
import dev.orither.feature.devices.Computers
import dev.orither.feature.system.phoneName
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

/** This phone's connection to its paired computers. */
object Link {
    private val json = Json { ignoreUnknownKeys = true }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val paired = MutableStateFlow<List<Peer>>(emptyList())
    private val started = MutableStateFlow(false)

    /** What the computers are called on this phone. */
    private lateinit var names: Computers

    /** Of each computer that is there. Only the thread that says what happens on the link uses it. */
    private val connections = HashMap<String, Connection>()

    /** Paired computers, kept up to date. */
    val peers: StateFlow<List<Peer>> = paired

    /** Whether [peers] means anything yet. */
    val ready: StateFlow<Boolean> = started

    /**
     * The computers of the last time, each of them away, for whoever cannot wait until [ready]: the link
     * takes a moment to start. Null if they cannot be read.
     */
    fun before(context: Context): List<Peer>? = runCatching {
        val written = folder(context).resolve("peers.json")
        if (written.exists()) json.decodeFromString<List<Peer>>(written.readText()).map(Computers.of(context)::named) else emptyList()
    }.getOrNull()

    private fun folder(context: Context) = context.filesDir.resolve("link")

    /** The computer features should talk to when nothing more specific is known. */
    val activePeer: Peer? get() = paired.value.firstOrNull { it.online }

    /** Brings the link online. Later calls return right away. */
    fun start(context: Context) {
        val app = context.applicationContext
        CleanStart.finish(app)
        names = Computers.of(app)
        Native.start(app, folder(app).path, phoneName(app)) { event ->
            handle(json.decodeFromString<Update>(event))
        }
        refresh()
        scope.launch { names.all.drop(1).collect { refresh() } }
        started.value = true
    }

    /**
     * Links with the computer that made [key] for this phone, over its cable. The key can start the
     * app, and arrive before the service has brought the link online, so it waits for that first.
     */
    suspend fun join(key: String): Peer {
        started.first { it }
        return json.decodeFromString(awaiting { Native.join(key, it) })
    }

    /** Forgets a computer. A tap on a notice can start the app only for this, so it waits for the link as [join] does. */
    suspend fun unpair(peer: String) {
        started.first { it }
        Native.unpair(peer)
    }

    fun networkChanged() = Native.networkChanged()

    /** Tries once more to reach [peer], and says what stands in the way. Takes 3 seconds at most. */
    suspend fun diagnose(peer: String): Diagnosis {
        started.first { it }
        return json.decodeFromString(awaiting { Native.diagnose(peer, it) })
    }

    suspend fun call(peer: String, feature: String, method: String, body: JsonElement = JsonNull): JsonElement =
        json.parseToJsonElement(awaiting { Native.call(peer, feature, method, body.toString(), it) })

    /** Tells a computer something, unless the person turned off what it is about. */
    fun notify(peer: String, feature: String, method: String, body: JsonElement = JsonNull) {
        if (Features.mayTell(peer, feature, method, body)) Native.notify(peer, feature, method, body.toString())
    }

    /** Tells every connected computer, skipping those that went away. */
    fun broadcast(feature: String, method: String, body: JsonElement = JsonNull) {
        paired.value.filter { it.online }.forEach { peer ->
            runCatching { notify(peer.id, feature, method, body) }
        }
    }

    suspend fun open(peer: String, feature: String, method: String, body: JsonElement = JsonNull): LinkStream =
        LinkStream(awaiting { Native.open(peer, feature, method, body.toString(), it) }.toLong())

    /** Offers a connected socket as a way to reach a computer. Takes ownership of [socket]. */
    suspend fun addNearby(socket: ParcelFileDescriptor): String =
        json.decodeFromString(awaiting { Native.addNearby(socket.detachFd(), it) })

    private fun handle(update: Update) {
        when (update) {
            is Update.Paired -> refresh()
            is Update.Unpaired -> {
                refresh()
                Features.unlinked(update.peer)
            }
            is Update.Connected -> {
                Log.i("Orither", "linked with a computer")
                refresh()
                // It connects anew before its old connection was missed, as when its cable is plugged in.
                connections.put(update.peer.id, Connection())?.job?.cancel()
                Features.connected(names.named(update.peer))
            }
            is Update.Disconnected -> {
                Log.i("Orither", "a computer's link ended")
                refresh()
                connections.remove(update.peer)?.job?.cancel()
                Features.disconnected(update.peer)
            }
            is Update.Route -> {
                refresh()
                Features.route(update.peer, update.route)
            }
            // A computer newer than this app may send what it does not know: never worth a crash.
            is Update.Notice -> scope.launch {
                runCatching { Features.notice(update.feature, update.method, update.body, update.peer) }
                    .onFailure { Log.w("Orither", "notice ${update.feature}.${update.method}: ${it.message}") }
            }
            is Update.Call -> scope.launch(connection(update.peer)) {
                runCatching { Features.call(update.feature, update.method, update.body, update.peer) }
                    .onSuccess { Native.respond(update.handle, true, it.toString()) }
                    .onFailure { Native.respond(update.handle, false, it.message ?: "failed") }
            }
            is Update.Stream -> scope.launch(connection(update.peer)) {
                val stream = LinkStream(update.handle)
                runCatching {
                    Features.stream(update.feature, update.method, update.body, stream, update.peer)
                }.onFailure { stream.close() }
            }
        }
    }

    /** The one a call or a stream comes on, or one that is over, for what was still on its way as it ended. */
    private fun connection(peer: String) = connections[peer] ?: Connection().also { it.job.cancel() }

    /** One at a time, so that no older answer comes after a newer one. */
    @Synchronized
    private fun refresh() {
        paired.value = json.decodeFromString<List<Peer>>(Native.peers()).map(names::named)
    }

    private suspend fun awaiting(start: (Native.Reply) -> Unit): String =
        suspendCancellableCoroutine { continuation ->
            start { result, error ->
                if (result != null) {
                    continuation.resume(result)
                } else {
                    continuation.resumeWithException(LinkException(error.orEmpty()))
                }
            }
        }
}
