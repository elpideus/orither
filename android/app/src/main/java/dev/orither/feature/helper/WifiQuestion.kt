package dev.orither.feature.helper

import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * How long the engine has to start all the same before the person is asked about a Wi-Fi. Right after
 * a start of the phone its Wi-Fi goes by another name until all of it is known, and looks like one
 * nobody has allowed. The engine starts moments later.
 */
private val CERTAIN_AFTER = 30.seconds

/** The notice that asks. */
internal interface WifiNotice {
    /** Whether it could be shown. */
    fun show(): Boolean

    /** Takes it away, and says whether it was still there: the person may have put it aside. */
    fun takeBack(): Boolean
}

/**
 * Asks once for each Wi-Fi, quietly, whether the engine may start on it. Only the person knows whether
 * they trust it: without their tap nothing asks. It is asked once it is certain that the engine does
 * not start without, and taken back once it runs.
 */
internal class WifiQuestion(
    private val known: NetworkMemory,
    private val here: () -> String?,
    private val runs: StateFlow<Boolean>,
    private val scope: CoroutineScope,
    private val notice: WifiNotice,
) {
    private var about: String? = null
    private var waiting: Job? = null

    /** The Wi-Fi that the question on the screen is about. */
    private var asked: String? = null

    /** The engine could not start on [network], where the person has not allowed it. */
    @Synchronized
    fun raise(network: String) {
        if (runs.value || !known.untold(network)) return
        if (waiting?.isActive == true && about == network) return
        waiting?.cancel()
        about = network
        waiting = scope.launch {
            if (withTimeoutOrNull(CERTAIN_AFTER) { runs.first { it } } == null) ask(network)
        }
    }

    @Synchronized
    private fun ask(network: String) {
        if (runs.value || here() != network || known.allowed(network) || !known.untold(network)) return
        if (!notice.show()) return
        asked = network
        known.told(network)
    }

    /** The engine runs. A question nobody has looked at yet may come again when it does not. */
    @Synchronized
    fun engineRuns() {
        waiting?.cancel()
        // Also one that an app stopped meanwhile left there.
        if (notice.takeBack()) (asked ?: here())?.let(known::untell)
        asked = null
    }
}
