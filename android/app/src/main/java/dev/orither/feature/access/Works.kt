package dev.orither.feature.access

import android.content.Context
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.body
import dev.orither.feature.control.ControlService
import dev.orither.feature.helper.Helper
import dev.orither.feature.text
import dev.orither.link.Link
import dev.orither.ui.Thing
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject

/** One tap in Settings changes several things at once. */
private const val SETTLE_MS = 200L

/**
 * What a computer can use on this phone and what is missing, kept true while anything changes: the
 * one place that knows. The computers and the phone's own screens both show it, and a feature that
 * cannot do something asks it for the words ([why]).
 */
internal class Works(
    private val context: Context,
    private val helper: Helper,
    private val switches: Switches,
) : Feature {
    override val id = "access"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val looks = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    private val current: MutableStateFlow<Working>

    /** Reads what decides [now]. */
    val phone = Phone(context)

    /** What works at this moment. */
    val now: StateFlow<Working>

    init {
        current = MutableStateFlow(working(facts()))
        now = current
        @OptIn(FlowPreview::class)
        scope.launch {
            merge(looks, phone.changes(), helper.watch.running.map {}, helper.keptFrom.map {}, ControlService.running.map {}).debounce(SETTLE_MS).collect { look() }
        }
    }

    /** Looks again soon, after something that Android does not tell of. */
    fun lookAgain() {
        looks.tryEmit(Unit)
    }

    /** What works, read again now. */
    @Synchronized
    fun look(): Working {
        val found = working(facts())
        if (found != current.value) {
            current.value = found
            Link.peers.value.forEach { if (it.online) tell(it.id) }
        }
        return found
    }

    /** Tells [computer] what works for it. */
    private fun tell(computer: String) {
        runCatching { Link.notify(computer, id, "changed", body(now.value.without(switches.offFor(computer)))) }
    }

    /** Why this phone cannot do [doing], which [what] is for, in words for the person at the computer. */
    fun why(what: What, doing: String): String = when (look()[what].missing.firstOrNull()) {
        null -> "Your phone couldn't $doing just now."
        Need.TURNED_OFF -> TurnedOff().message.orEmpty()
        Need.EXTENDED -> helper.missing(doing)
        else -> "Your phone can't $doing yet. Open Orither on it" + (Thing.of(what.id)?.let { " and turn on “${context.getString(it.title)}”." } ?: " to turn that on.")
    }

    /**
     * Turns [what] on or off for every computer. Only a tap on one of the phone's own screens may
     * call this. Off ends at once whatever of it runs.
     */
    fun allow(what: What, on: Boolean) {
        switches.set(what, on)
        look()
        if (!on) Features.turnedOff(what)
    }

    /** Shares the clipboard with [computer] or keeps it from it, by a tap as for [allow]. */
    fun shareClipboard(computer: String, on: Boolean) {
        switches.shareClipboard(computer, on)
        tell(computer)
        if (!on) Features.clipboardKeptFrom(computer)
    }

    /** Linked again, it is a new computer. */
    override fun unlinked(peer: String) = switches.shareClipboard(peer, true)

    /** Turns these off, for the cable's setup, and returns those that were on. */
    fun turnOff(things: Set<What>): Set<What> = (things - switches.off.value).onEach { allow(it, false) }

    private suspend fun lookNow(): Working {
        helper.watch.check()
        return look()
    }

    /** What works, with each [Need] that is met, for the computer that sets the phone up over a cable. */
    suspend fun listGranted(): JsonElement = JsonObject(body(lookNow()).jsonObject + ("granted" to body(facts().granted())))

    private fun facts() = phone.facts(helper.watch.running.value, switches.off.value, helper.keptFrom.value)

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        "list" -> body(lookNow().without(switches.offFor(peer)))
        "ask" -> {
            val what = body.text("id")
            body(mapOf("shown" to Guide.ask(context, requireNotNull(What.of(what)) { "nothing on the phone is called $what" }).id))
        }
        else -> super.call(method, body, peer)
    }

    override fun allowed() = lookAgain()
}
