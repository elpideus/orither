package dev.orither.feature.calls

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield

private const val HOME = "home"
private const val WORK = "work"

class CallSoundTest {
    private var now = 0L
    private val sound = CallSound { now }

    private fun atBoth() = listOf(sound.at(HOME), sound.at(WORK))

    /** [peer] takes the sound, as over its link, until the job ends. */
    private suspend fun CoroutineScope.takes(peer: String): Job {
        val taken = CompletableDeferred<Unit>()
        val job = launch { sound.give(peer, { taken.complete(Unit) }, { true }) }
        taken.await()
        return job
    }

    /** A call that somebody had at [peer], and that is over. */
    private suspend fun CoroutineScope.hadOneAt(peer: String) {
        sound.begin()
        sound.choose(peer)
        takes(peer).cancelAndJoin()
        sound.end()
    }

    @Test
    fun answeringAtOneComputerNeverOpensTheOther() = runBlocking {
        hadOneAt(WORK)
        sound.begin()
        sound.choose(HOME)
        sound.actedAt(HOME)
        assertEquals(listOf(SoundAt.HERE, SoundAt.PHONE), atBoth())
        val home = takes(HOME)
        assertEquals(listOf(SoundAt.HERE, SoundAt.ANOTHER), atBoth())
        home.cancelAndJoin()
    }

    @Test
    fun aCallTakenOnThePhoneStaysThere() = runBlocking {
        // With one computer as with two, and right after they had a call there.
        hadOneAt(HOME)
        now += 1_000
        sound.begin()
        assertEquals(listOf(SoundAt.PHONE, SoundAt.PHONE), atBoth())
        sound.choose(HOME)
        assertEquals(listOf(SoundAt.HERE, SoundAt.PHONE), atBoth())
    }

    @Test
    fun aLinkThatDropsLeavesTheCallOnThePhone() = runBlocking {
        hadOneAt(WORK)
        sound.begin()
        sound.choose(HOME)
        takes(HOME).cancelAndJoin()
        // It may have it again once it is back.
        assertEquals(listOf(SoundAt.HERE, SoundAt.PHONE), atBoth())
    }

    @Test
    fun choosingItElsewhereEndsItHere() = runBlocking {
        sound.begin()
        sound.choose(HOME)
        val home = takes(HOME)
        sound.choose(WORK)
        withTimeout(2_000) { home.join() }
        assertEquals(listOf(SoundAt.PHONE, SoundAt.HERE), atBoth())
        val work = takes(WORK)
        assertEquals(listOf(SoundAt.ANOTHER, SoundAt.HERE), atBoth())
        // Phone, at whichever of them, is the phone for both.
        sound.choose(null)
        withTimeout(2_000) { work.join() }
        assertEquals(listOf(SoundAt.PHONE, SoundAt.PHONE), atBoth())
    }

    @Test
    fun aSecondCallAnsweredElsewhereToTalkOnThePhoneTakesTheSoundAway() = runBlocking {
        sound.begin()
        sound.choose(HOME)
        val home = takes(HOME)
        sound.actedAt(HOME)
        assertEquals(SoundAt.HERE, sound.at(HOME))
        sound.actedAt(WORK)
        withTimeout(2_000) { home.join() }
        assertEquals(listOf(SoundAt.PHONE, SoundAt.PHONE), atBoth())
    }

    @Test
    fun aDialledCallMayTakeAMomentToBegin() {
        sound.choose(HOME)
        now += 5_000
        sound.begin()
        assertEquals(listOf(SoundAt.HERE, SoundAt.PHONE), atBoth())
        sound.end()
        // Nothing came of this one, and somebody calls an hour later.
        sound.choose(HOME)
        now += 3_600_000
        sound.begin()
        assertEquals(listOf(SoundAt.PHONE, SoundAt.PHONE), atBoth())
    }

    @Test
    fun itEndsWhenTheComputerWantsNoMore() = runBlocking {
        sound.choose(HOME)
        var open = true
        var told = 0
        val home = launch { sound.give(HOME, { told += 1 }, { open }) }
        withTimeout(2_000) { while (told == 0) yield() }
        assertTrue(home.isActive)
        open = false
        withTimeout(2_000) { home.join() }
        assertEquals(2, told)
        assertEquals(SoundAt.PHONE, sound.at(WORK))
    }
}
