package dev.orither.feature.hardware

import android.content.Context
import dev.orither.feature.Feature
import dev.orither.feature.access.What
import dev.orither.feature.capture.Captures
import dev.orither.feature.capture.Channel
import dev.orither.feature.text
import dev.orither.link.Link
import dev.orither.link.LinkStream
import dev.orither.link.Peer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** How often it looks whether the camera still films. */
private const val LOOK_EVERY_MS = 1_000L

/** Whoever captures the screen, and with the microphone and the camera. */
internal interface Lender {
    /** What is lent now, by session. */
    val lent: Map<String, Stop>

    /** What the engine lends, by computer. What the app lends has a notice of its own. */
    val byEngine: Flow<Map<String, Set<What>>>

    fun end(session: String)
}

/** What of [which] the [captures] use, by computer. */
internal fun used(captures: Collection<Captures.Capture>, which: Set<What> = HARDWARE): Map<String, Set<What>> =
    captures.filter { it.what in which }.groupBy({ it.peer }) { it.what }.mapValues { it.value.toSet() }

/**
 * The person's say over the microphone and the camera while computers use them: the notice that
 * tells of it, and of the screen, "Stop", and allowing it again. The captures themselves are [Lender]'s.
 */
internal class Hardware(private val context: Context) : Feature {
    override val id = "hardware"
    private val stops = HardwareStops(context.getSharedPreferences(id, Context.MODE_PRIVATE))
    private val notice = HardwareNotice(context, stops)
    private lateinit var lender: Lender

    /** What the person ended with "Stop" and did not allow again yet. */
    val stopped: StateFlow<Set<Stop>> get() = stops.now

    fun follow(lender: Lender) {
        this.lender = lender
        notice.follow(lender.byEngine, CoroutineScope(SupervisorJob() + Dispatchers.Default))
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        // The person turned it on again at the computer.
        "again" -> {
            val what = requireNotNull(What.of(body.text("what"))?.takeIf { it in HARDWARE }) { "no such device" }
            allow { it == Stop(peer, what) }
            JsonPrimitive(true)
        }
        else -> super.call(method, body, peer)
    }

    /**
     * Tells the computer how to turn the pictures of the camera it films with: a byte with the quarters
     * clockwise, now and each time that changes, for as long as it films.
     */
    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        if (method != "turns") return super.stream(method, body, stream, peer)
        val session = body.text("session")
        val films = { stream.isOpen && lender.lent[session] == Stop(peer, What.CAMERA) }
        if (!films()) return stream.close()
        val told = Channel()
        stream.attachCapture(told.theirs(), peer)
        try {
            coroutineScope {
                val telling = launch { turns(context).collect { told.output.write(it / QUARTER) } }
                while (films()) delay(LOOK_EVERY_MS)
                telling.cancel()
            }
        } finally {
            told.close()
        }
    }

    /** Throws, in words for the computer, where the person stopped [peer] from using [what]. */
    fun check(peer: String, what: What) {
        if (Stop(peer, what) !in stops) return
        tellStopped(peer, what, null)
        error("Stopped on your phone. Turn the ${what.id} on again in Orither here, or on your phone.")
    }

    /**
     * The person ends [ending], and it stays ended, also where it ended by itself just before: a
     * program may be starting it again. The computer hears why, since a stream that ends does not say.
     * The screen only ends: somebody at the computer has to ask for it anew.
     */
    fun stop(ending: Set<Stop>) {
        val lasting = ending.filterTo(HashSet()) { it.what in HARDWARE }
        // First of all, so that no program gets it back meanwhile.
        stops.add(lasting)
        for (stop in ending) {
            val sessions = lender.lent.filterValues { it == stop }.keys
            if (stop in lasting) tellStopped(stop.peer, stop.what, sessions.firstOrNull())
            sessions.forEach(lender::end)
        }
        lasting.map { it.peer }.distinct().forEach(notice::showStopped)
    }

    /** Another computer has what [session] lent to [from] now. Nobody stopped it for good. */
    fun taken(session: String, from: Stop) = tell(from.peer, "taken", from.what, session)

    /** The person allows again what they stopped. */
    fun allow(which: (Stop) -> Boolean) {
        for (stop in stops.lift(which)) {
            notice.showStopped(stop.peer)
            tell(stop.peer, "resumed", stop.what, null)
        }
    }

    /** It may have been away when the person stopped something, or have forgotten. */
    override fun connected(peer: Peer) = stops.now.value.filter { it.peer == peer.id }.forEach { tellStopped(it.peer, it.what, null) }

    override fun unlinked(peer: String) = forget { it.peer == peer }

    /** Once the person turns it on again after this, it is on for every computer. */
    override fun turnedOff(what: What) = forget { it.what == what }

    private fun forget(which: (Stop) -> Boolean) = stops.lift(which).map { it.peer }.distinct().forEach(notice::showStopped)

    private fun tellStopped(peer: String, what: What, session: String?) = tell(peer, "stopped", what, session)

    private fun tell(peer: String, method: String, what: What, session: String?) {
        val body = buildJsonObject {
            put("what", what.id)
            if (method != "resumed") put("session", session)
        }
        runCatching { Link.notify(peer, id, method, body) }
    }
}
