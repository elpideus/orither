package dev.orither.feature.helper

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class TurnTest {
    private var running = false

    private fun TestScope.turn() = Turn({ running }, { currentTime })

    @Test
    fun oneStartsItAndTheOthersFindItRunning() = runTest {
        val turn = turn()
        val others = listOf("work", "laptop", OWN)
        assertTrue(turn.take("home"))
        val waiting = others.map { async { turn.take(it) } }
        advanceTimeBy(3_000)
        assertTrue(waiting.none { it.isCompleted })
        running = true
        assertEquals(others.map { false }, waiting.map { it.await() })
        // It stopped since, and whoever comes first starts it again, at once.
        running = false
        val asked = currentTime
        assertTrue(turn.take("work"))
        assertEquals(asked, currentTime)
    }

    @Test
    fun whoeverWaitsTakesOverWhenNothingCame() = runTest {
        val turn = turn()
        assertTrue(turn.take("home"))
        val took = mutableListOf<Pair<String, Long>>()
        for (computer in listOf("work", "laptop")) {
            launch {
                if (turn.take(computer)) took += computer to currentTime
            }
        }
        advanceTimeBy(30_000)
        // Home left in the middle, and one of them went after a while: only one.
        assertEquals(listOf("work"), took.map { it.first })
        assertTrue(took.single().second in 20_000..21_000, "$took")
        running = true
        advanceTimeBy(1_000)
        assertEquals(1, took.size)
    }

    @Test
    fun oneThatTriesAgainNeedNotWaitForItself() = runTest {
        val turn = turn()
        assertTrue(turn.take("home"))
        assertTrue(turn.take("home"))
        assertEquals(0, currentTime)
    }

    @Test
    fun whoeverLeavesTheQueueHoldsUpNobody() = runTest {
        val turn = turn()
        assertTrue(turn.take("home"))
        val gone = launch { turn.take("work") }
        delay(1_000)
        gone.cancel()
        running = true
        assertFalse(turn.take("laptop"))
    }
}
