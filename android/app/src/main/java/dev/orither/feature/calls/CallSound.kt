package dev.orither.feature.calls

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** A call that begins this soon after a computer asked for one is the one it asked for. */
private const val ASKED_WITHIN_MS = 15_000L

/** How often it looks whether a computer still takes the sound. */
private const val LOOK_EVERY_MS = 500L

/** Where the calls' sound is, as one computer is told. No computer learns which other one has it. */
@Serializable
internal enum class SoundAt {
    /** At this computer, as soon as it takes it. */
    @SerialName("here") HERE,
    @SerialName("another") ANOTHER,
    @SerialName("phone") PHONE,
}

/**
 * Which one computer may have the sound of the calls on this phone, its microphone and speakers.
 *
 * It is the one where the person answered or dialled to talk there, or chose Computer, last and during
 * these calls. Without that they stay on the phone, whatever was chosen in earlier ones: nobody may be
 * sitting at that computer, or somebody else. One whose link drops keeps its turn, so the call is on
 * the phone until it is back, and never moves on to another by itself.
 */
internal class CallSound(private val clock: () -> Long = System::currentTimeMillis) {
    /** Where the person wants it, on the phone without a [computer]. */
    private data class Choice(val computer: String?, val at: Long)

    private data class State(
        val choice: Choice? = null,
        /** The computers that take the sound now, once for each call. */
        val taking: List<String> = emptyList(),
    )

    private val state = MutableStateFlow(State())

    /** The person wants the calls going on, or the one about to begin, at [computer] or else on the phone. */
    fun choose(computer: String?) = state.update { it.copy(choice = Choice(computer, clock())) }

    /** The person answers or dials at [computer], so the sound goes to no other. */
    fun actedAt(computer: String) {
        if (state.value.choice?.computer != computer) choose(null)
    }

    /** The first call begins. What was chosen long before it was about another. */
    fun begin() = state.update { now -> now.copy(choice = now.choice?.takeIf { clock() - it.at <= ASKED_WITHIN_MS }) }

    /** No call is left. */
    fun end() = state.update { it.copy(choice = null) }

    /** Where the sound is for [peer]. */
    fun at(peer: String): SoundAt = state.value.at(peer)

    private fun State.at(peer: String): SoundAt = when (choice?.computer) {
        null -> SoundAt.PHONE
        peer -> SoundAt.HERE
        in taking -> SoundAt.ANOTHER
        else -> SoundAt.PHONE
    }

    /** [peer] takes a call's sound, until it no longer [wants] it or it is no longer its turn. */
    suspend fun give(peer: String, changed: () -> Unit, wants: () -> Boolean) {
        state.update { it.copy(taking = it.taking + peer) }
        try {
            changed()
            while (wants()) {
                val over = withTimeoutOrNull(LOOK_EVERY_MS) { state.first { it.at(peer) != SoundAt.HERE } }
                if (over != null) break
            }
        } finally {
            state.update { it.copy(taking = it.taking - peer) }
            changed()
        }
    }
}
