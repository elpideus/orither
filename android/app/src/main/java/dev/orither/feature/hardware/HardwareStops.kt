package dev.orither.feature.hardware

import android.content.SharedPreferences
import androidx.core.content.edit
import dev.orither.feature.access.What
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.updateAndGet

private const val STOPPED = "stopped"

/** The microphone and the camera, which someone in the room should always know of. */
internal val HARDWARE = setOf(What.MICROPHONE, What.CAMERA)

/** What the phone's notifications name while a computer has it. An app's window shows nothing of what is on the phone. */
internal val NAMED = HARDWARE + What.SCREEN

/** The person stopped the computer [peer] from using [what]. */
internal data class Stop(val peer: String, val what: What) {
    /** For the app's files and the notices' buttons. */
    override fun toString() = "${what.id} $peer"

    companion object {
        fun of(line: String): Stop? = What.of(line.substringBefore(' '))?.let { Stop(line.substringAfter(' '), it) }
    }
}

/**
 * What the person ended with "Stop". A program on a computer may ask again a moment later, so it
 * stays ended until the person turns it on again, there or here. Kept in the app's private files:
 * a restart of the phone is no yes.
 */
internal class HardwareStops(private val memory: SharedPreferences) {
    private val current = MutableStateFlow(read())
    val now: StateFlow<Set<Stop>> = current

    operator fun contains(stop: Stop) = stop in current.value

    fun add(more: Set<Stop>) = change { it + more }

    /** The person turned them on again. Returns what was stopped. */
    fun lift(which: (Stop) -> Boolean): Set<Stop> {
        val lifted = current.value.filterTo(HashSet(), which)
        if (lifted.isNotEmpty()) change { it - lifted }
        return lifted
    }

    private fun change(to: (Set<Stop>) -> Set<Stop>) {
        val stops = current.updateAndGet(to)
        memory.edit { putStringSet(STOPPED, stops.mapTo(HashSet(), Stop::toString)) }
    }

    private fun read(): Set<Stop> = memory.getStringSet(STOPPED, null).orEmpty().mapNotNullTo(HashSet(), Stop::of)
}
