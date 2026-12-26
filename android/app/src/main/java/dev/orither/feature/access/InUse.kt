package dev.orither.feature.access

import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** The computer [peer] uses [what] of this phone, [since] when (`elapsedRealtime`). */
internal data class Use(val what: What, val peer: String, val since: Long)

/**
 * What computers use of this phone at this moment, for the person to see and to end.
 *
 * A computer asks for a capture and may never say that it is done with it, and a capture can end by
 * itself. So only the streams that carry something count, for as long as they are open: whoever hands
 * a stream to a computer adds it here. Several of one kind, like a screen's picture and its sound, are one [Use].
 */
internal class InUse(
    private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
    private val clock: () -> Long = SystemClock::elapsedRealtime,
) {
    private class Carried(val use: Use, val isOpen: () -> Boolean, val stop: suspend () -> Unit)

    private val carried = mutableListOf<Carried>()
    private val current = MutableStateFlow(emptyList<Use>())
    private var looking: Job? = null

    /** The newest first. */
    val now: StateFlow<List<Use>> = current

    /** A stream begins that serves [what] for [peer], and does while [isOpen]. [stop] ends all that belongs to it, at the computer too. */
    fun add(what: What, peer: String, isOpen: () -> Boolean, stop: suspend () -> Unit) {
        synchronized(carried) { carried += Carried(Use(what, peer, clock()), isOpen, stop) }
        look()
        synchronized(carried) {
            if (looking?.isActive == true) return
            looking = scope.launch {
                do delay(LOOK_EVERY_MS) while (look())
            }
        }
    }

    /** The person wants [use] to end. */
    fun stop(use: Use) {
        val ending = synchronized(carried) { carried.filter { it.use.what == use.what && it.use.peer == use.peer } }
        scope.launch {
            ending.forEach { runCatching { it.stop() } }
            look()
        }
    }

    /** Drops what ended. False once nothing is left to look at. */
    internal fun look(): Boolean = synchronized(carried) {
        carried.removeAll { !it.isOpen() }
        current.value = carried.map { it.use }.groupBy { it.what to it.peer }.values.map { same -> same.minBy { it.since } }.sortedByDescending { it.since }
        if (carried.isEmpty()) looking = null
        carried.isNotEmpty()
    }

    private companion object {
        const val LOOK_EVERY_MS = 1_000L
    }
}

/** One for the whole app. */
internal val inUse = InUse()
