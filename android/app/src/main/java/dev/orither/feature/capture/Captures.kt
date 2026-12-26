package dev.orither.feature.capture

import dev.orither.feature.access.What
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** How long a computer may take to open the stream of what it asked for. */
private const val TAKEN_WITHIN_MS = 4_000L

/** How often it looks whether the computer still takes it. */
private const val LOOK_EVERY_MS = 1_000L

/**
 * What this phone captures for computers, whether the engine or this app does it, each by the name a
 * computer knows it by and from before it starts until nothing of it runs any more.
 *
 * None runs without somebody taking it. Each belongs to the connection it was asked for on and ends
 * with it, also while it still starts: a computer that connects anew, as when its cable is plugged
 * in, has lost what it asked for before. And one whose stream nobody opens, or takes any more, ends by itself.
 */
internal class Captures(
    private val scope: CoroutineScope,
    /** Hears of one that ends because another computer asked for the same, before it does. */
    private val taken: (name: String, capture: Capture) -> Unit = { _, _ -> },
) {
    private val all = MutableStateFlow(emptyMap<String, Capture>())

    /** All of them, by name. */
    val now: StateFlow<Map<String, Capture>> = all

    /**
     * Adds what [work] captures until it is cancelled or ends by itself. It returns only once nothing
     * of it runs any more, and calls what it is given once a computer can open the streams. It
     * begins with [Capture.begin], after those that [replaces] names are gone. [app] is the one it
     * has a window for.
     */
    fun add(
        name: String,
        what: What,
        peer: String,
        connection: Job,
        replaces: (Capture) -> Boolean,
        app: String? = null,
        work: suspend (begun: () -> Unit) -> Unit,
    ): Capture {
        val capture = Capture(what, peer, app)
        synchronized(this) {
            val before = now.value.filterValues(replaces)
            capture.job = CoroutineScope(scope.coroutineContext + connection).launch(start = CoroutineStart.LAZY) {
                // Told to whoever waits for it to begin. What ends later has nobody to tell.
                runCatching {
                    before.forEach { (name, other) ->
                        if (other.peer != peer) taken(name, other)
                        other.end()
                    }
                    coroutineScope {
                        val watching = launch { capture.untilUnused() }
                        work { if (isActive) capture.begun.complete(Unit) }
                        watching.cancel()
                    }
                }.onFailure { if (it !is CancellationException) capture.begun.completeExceptionally(it) }
            }
            all.update { it + (name to capture) }
        }
        capture.job.invokeOnCompletion {
            all.update { it - name }
            capture.begun.completeExceptionally(IllegalStateException("Your phone ended it before it began."))
        }
        return capture
    }

    /** Ends those that [which] names. */
    fun end(which: (Capture) -> Boolean) = now.value.values.filter(which).forEach { it.job.cancel() }

    /** Another computer has what this one captured, and hears that this ends for it. */
    fun leave(name: String) {
        val capture = now.value[name] ?: return
        taken(name, capture)
        capture.job.cancel()
    }

    class Capture(val what: What, val peer: String, val app: String?) {
        internal lateinit var job: Job
        internal val begun = CompletableDeferred<Unit>()
        private val taken = CompletableDeferred<() -> Boolean>()

        /** Starts it. Throws why it could not. */
        suspend fun begin() {
            job.start()
            begun.await()
        }

        /** The computer takes it for as long as [isOpen]. */
        fun takenWhile(isOpen: () -> Boolean) = taken.complete(isOpen)

        /** Ends it, and returns once it is gone. */
        suspend fun end() = job.cancelAndJoin()

        internal suspend fun untilUnused() {
            begun.await()
            val isOpen = withTimeoutOrNull(TAKEN_WITHIN_MS) { taken.await() }
            if (isOpen != null) while (isOpen()) delay(LOOK_EVERY_MS)
            job.cancel()
        }
    }
}
