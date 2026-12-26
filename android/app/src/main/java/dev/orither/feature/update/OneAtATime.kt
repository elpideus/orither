package dev.orither.feature.update

import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withTimeoutOrNull

/** A computer looks for two seconds at what comes and goes over its link. */
private const val SAYS_WITHIN_MS = 6_000L

/**
 * One computer updates this app at a time, and not while another one has a call, a screen, an app, a
 * file or sound of this phone: installing ends the app, and with it all of that. [others] are the
 * computers that are there besides one, and [uses] asks one of them.
 */
internal class OneAtATime(private val others: (than: String) -> List<String>, private val uses: suspend (computer: String) -> Boolean) {
    private val updating = AtomicReference<String?>()

    /** Whether an update by [computer] would end nothing of another one's. */
    suspend fun isFree(computer: String): Boolean {
        if (updating.get().let { it != null && it != computer }) return false
        return coroutineScope {
            // One that says nothing in time may be at it. One whose link has just ended is not.
            others(computer).map { other -> async { withTimeoutOrNull(SAYS_WITHIN_MS) { runCatching { uses(other) }.getOrDefault(false) } ?: true } }
                .awaitAll().none { it }
        }
    }

    /** Runs [update] by [computer], or returns null while another update runs. */
    suspend fun <T> run(computer: String, update: suspend () -> T): T? {
        if (!updating.compareAndSet(null, computer)) return null
        try {
            return update()
        } finally {
            updating.set(null)
        }
    }
}
