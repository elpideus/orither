package dev.orither.feature.capture

import dev.orither.feature.access.What
import dev.orither.feature.hardware.NAMED
import dev.orither.feature.hardware.used
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext

/** How long the camera of these tests takes to start, and to be gone. */
private const val STARTS_IN = 1_000L
private const val GONE_IN = 200L

@OptIn(ExperimentalCoroutinesApi::class)
class CapturesTest {
    /** What films or listens, as against what is asked for. */
    private val runs = mutableSetOf<String>()

    /** Those whose computers heard that another one took them. */
    private val taken = mutableListOf<String>()

    private fun TestScope.captures() = Captures(backgroundScope, taken = { name, _ -> taken += name })

    /** Over with the test at the latest, or what runs for it would go on in virtual time for ever. */
    private fun TestScope.connection(): Job = SupervisorJob(backgroundScope.coroutineContext.job)

    private fun Captures.ask(name: String, on: Job, what: What = What.CAMERA, peer: String = "pc", replaces: (Captures.Capture) -> Boolean = { false }) =
        add(name, what, peer, on, replaces) { begun ->
            try {
                runs += name
                delay(STARTS_IN)
                begun()
                awaitCancellation()
            } finally {
                withContext(NonCancellable) { delay(GONE_IN) }
                runs -= name
            }
        }

    private fun Captures.inUse() = used(now.value.values)

    @Test
    fun theScreenIsNamedFromBeforeItStartsUntilItIsGoneAndAnAppsWindowNever() = runTest {
        val (captures, link) = captures() to connection()
        captures.ask("window", link, What.APP_WINDOWS)
        assertEquals(emptyMap(), used(captures.now.value.values, NAMED))
        val screen = captures.ask("screen", link, What.SCREEN).also { it.takenWhile { true } }
        val named = mapOf("pc" to setOf(What.SCREEN))
        assertEquals(named, used(captures.now.value.values, NAMED))
        assertEquals(emptyMap(), captures.inUse(), "the app's own service holds no screen")
        screen.begin()
        assertEquals(named, used(captures.now.value.values, NAMED))
        link.cancel()
        advanceTimeBy(GONE_IN - 1)
        assertEquals(named, used(captures.now.value.values, NAMED), "it still runs")
        advanceTimeBy(2)
        assertEquals(emptyMap(), used(captures.now.value.values, NAMED))
    }

    @Test
    fun oneEndsWithTheConnectionItWasAskedForOnWheneverThatIs() = runTest {
        // While it starts, as it has begun, and while the computer takes it.
        for (after in listOf(0, 1, STARTS_IN - 1, STARTS_IN, STARTS_IN + 1, 3 * STARTS_IN)) {
            val (captures, old, new) = Triple(captures(), connection(), connection())
            val lost = captures.ask("lost", old)
            val asking = backgroundScope.launch { runCatching { lost.begin() } }
            lost.takenWhile { true }
            advanceTimeBy(after)
            old.cancel()
            val wanted = captures.ask("wanted", new).also { it.takenWhile { true } }
            backgroundScope.launch { runCatching { wanted.begin() } }
            advanceTimeBy(GONE_IN + 1)
            assertEquals(setOf("wanted"), runs, "after $after ms")
            assertEquals(setOf("wanted"), captures.now.value.keys, "after $after ms")
            assertTrue(asking.isCompleted, "whoever asked hears of it")
            new.cancel()
            advanceTimeBy(GONE_IN + 1)
            assertEquals(emptySet(), runs)
        }
    }

    @Test
    fun nothingStartsForAConnectionThatIsOver() = runTest {
        val captures = captures()
        val over = connection().also { it.cancel() }
        assertFailsWith<IllegalStateException> { captures.ask("late", over).begin() }
        assertEquals(emptySet(), runs)
        assertTrue(captures.now.value.isEmpty())
    }

    @Test
    fun oneWaitsUntilThoseItReplacesAreGone() = runTest {
        val (captures, link) = captures() to connection()
        val first = captures.ask("first", link)
        backgroundScope.launch { runCatching { first.begin() } }
        captures.ask("other", link, What.MICROPHONE).let { backgroundScope.launch { it.begin() }; it.takenWhile { true } }
        advanceTimeBy(STARTS_IN / 2)
        val second = captures.ask("second", link) { it.what == What.CAMERA }
        backgroundScope.launch { second.begin() }
        runCurrent()
        assertEquals(setOf("first", "other"), runs, "the camera is not free yet")
        advanceTimeBy(GONE_IN + 1)
        assertEquals(setOf("second", "other"), runs)
    }

    @Test
    fun aComputerHearsThatAnotherOneTookItsCameraBeforeItIsGone() = runTest {
        val captures = captures()
        val filming = { it: Captures.Capture -> it.what == What.CAMERA }
        captures.ask("home", connection(), peer = "home").also { it.takenWhile { true } }.begin()
        backgroundScope.launch { captures.ask("work", connection(), peer = "work", replaces = filming).also { it.takenWhile { true } }.begin() }
        runCurrent()
        assertEquals(listOf("home"), taken)
        assertTrue("home" in runs, "it still ends")
        advanceTimeBy(GONE_IN + STARTS_IN + 1)
        assertEquals(setOf("work"), runs)
        // Asked for again by the computer that has it, it only starts anew.
        backgroundScope.launch { captures.ask("work again", connection(), peer = "work", replaces = filming).begin() }
        advanceTimeBy(GONE_IN + 1)
        assertEquals(setOf("work again"), runs)
        assertEquals(listOf("home"), taken)
    }

    @Test
    fun oneThatIsLeftForAnotherComputersEndsAndSaysSo() = runTest {
        val captures = captures()
        captures.ask("window", connection(), What.APP_WINDOWS).also { it.takenWhile { true } }.begin()
        captures.leave("window")
        captures.leave("window that is gone")
        advanceTimeBy(GONE_IN + 1)
        assertEquals(listOf("window"), taken)
        assertEquals(emptySet(), runs)
    }

    @Test
    fun oneThatNobodyOpensEndsWithinSeconds() = runTest {
        val captures = captures()
        captures.ask("forgotten", connection()).begin()
        val since = currentTime
        advanceTimeBy(3_000)
        assertEquals(setOf("forgotten"), runs, "a slow link takes a while to open it")
        advanceTimeBy(2_000)
        assertEquals(emptySet(), runs, "after ${currentTime - since} ms")
    }

    @Test
    fun oneRunsForAsLongAsItsStreamIsOpen() = runTest {
        val captures = captures()
        var open = true
        captures.ask("taken", connection()).also { it.begin() }.takenWhile { open }
        advanceTimeBy(60_000)
        assertEquals(setOf("taken"), runs)
        open = false
        advanceTimeBy(1_500)
        assertEquals(emptySet(), runs)
    }

    @Test
    fun whatIsInUseIsNamedFromBeforeItStartsUntilItIsGone() = runTest {
        val (captures, link) = captures() to connection()
        val camera = captures.ask("camera", link)
        captures.ask("screen", link, What.SCREEN)
        assertEquals(mapOf("pc" to setOf(What.CAMERA)), captures.inUse(), "the screen has no such notice")
        captures.ask("microphone", link, What.MICROPHONE).let { backgroundScope.launch { runCatching { it.begin() } } }
        camera.begin()
        assertEquals(mapOf("pc" to setOf(What.CAMERA, What.MICROPHONE)), captures.inUse())
        captures.end { it.what == What.CAMERA }
        runCurrent()
        assertTrue("camera" in runs)
        assertEquals(setOf(What.CAMERA, What.MICROPHONE), captures.inUse()["pc"], "it still films")
        advanceTimeBy(GONE_IN + 1)
        assertEquals(setOf(What.MICROPHONE), captures.inUse()["pc"])
        link.cancel()
        advanceTimeBy(GONE_IN + 1)
        assertEquals(emptyMap(), captures.inUse())
    }

    @Test
    fun whyOneCouldNotStartIsTold() = runTest {
        val captures = captures()
        val refused = captures.add("refused", What.CAMERA, "pc", connection(), { false }) { error("Your phone has no camera.") }
        assertEquals("Your phone has no camera.", assertFailsWith<IllegalStateException> { refused.begin() }.message)
        assertTrue(captures.now.value.isEmpty())
    }
}
