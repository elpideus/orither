package dev.orither.feature.update

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class OneAtATimeTest {
    private val there = mutableListOf("home", "work", "laptop")
    private val busy = mutableSetOf<String>()
    private val turns = OneAtATime({ than -> there - than }) { computer ->
        delay(2_000)
        computer in busy
    }

    @Test
    fun whatAnotherComputerUsesIsNotEnded() = runTest {
        assertTrue(turns.isFree("home"))
        busy += "work"
        assertFalse(turns.isFree("home"))
        // It knows of itself.
        assertTrue(turns.isFree("work"))
        there -= "work"
        assertTrue(turns.isFree("home"))
    }

    @Test
    fun theyAreAskedAtOnceAndOneThatIsSilentMayBeAtIt() = runTest {
        turns.isFree("home")
        assertEquals(2_000, currentTime)
        assertFalse(OneAtATime({ listOf("work") }) { awaitCancellation() }.isFree("home"))
        assertTrue(OneAtATime({ listOf("work") }) { error("the link ended") }.isFree("home"))
    }

    @Test
    fun oneUpdateRunsAtATime() = runTest {
        val first = launch { turns.run("home") { delay(60_000) } }
        runCurrent()
        assertNull(turns.run("work") { })
        assertFalse(turns.isFree("work"))
        // It asks again before the last byte.
        assertTrue(turns.isFree("home"))
        first.cancel()
        runCurrent()
        assertEquals("done", turns.run("work") { "done" })
        assertTrue(turns.isFree("home"))
    }
}
