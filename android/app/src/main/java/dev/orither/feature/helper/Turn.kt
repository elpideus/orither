package dev.orither.feature.helper

import kotlinx.coroutines.delay
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * How long whoever starts the engine has until it answers. It takes a second or so, and several
 * while the phone is busy with its own start.
 */
private const val TURN_MS = 20_000L
private const val LOOK_MS = 250L

/**
 * Whose turn it is to start the engine. A start replaces the engine that runs, so two computers
 * that find none at the same moment would each stop the other's. One goes, the others wait for what
 * comes of it, and the next one goes when nothing does, as when the first left in the middle.
 */
internal class Turn(private val runs: suspend () -> Boolean, private val now: () -> Long) {
    private val lock = Mutex()
    private var whose: String? = null
    private var until = 0L

    /** Waits until it is [who]'s turn. False once the engine runs, and there is nothing to start. */
    suspend fun take(who: String): Boolean {
        while (true) {
            lock.withLock {
                if (runs()) {
                    whose = null
                    return false
                }
                if (whose == null || whose == who || now() >= until) {
                    whose = who
                    until = now() + TURN_MS
                    return true
                }
            }
            delay(LOOK_MS)
        }
    }
}
