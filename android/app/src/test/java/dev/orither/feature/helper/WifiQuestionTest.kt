package dev.orither.feature.helper

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class WifiQuestionTest {
    private class Screen : WifiNotice {
        var isThere = false
        var times = 0

        override fun show(): Boolean {
            isThere = true
            times++
            return true
        }

        override fun takeBack() = isThere.also { isThere = false }
    }

    private val known = NetworkMemory(Disk())
    private val runs = MutableStateFlow(false)
    private val screen = Screen()
    private var here: String? = "home"

    private fun TestScope.question() = WifiQuestion(known, { here }, runs, backgroundScope, screen)

    @Test
    fun aHelperThatStartsAMomentLaterAsksNothing() = runTest {
        // Right after the phone's start its Wi-Fi goes by another name.
        here = "half known"
        val question = question()
        question.raise("half known")
        delay(3.seconds)
        here = "home"
        runs.value = true
        question.engineRuns()
        delay(5.minutes)
        assertEquals(0, screen.times)
        assertTrue(known.untold("half known"))
    }

    @Test
    fun itAsksOnceWhereTheHelperDoesNotStart() = runTest {
        val question = question()
        // The phone and its computers try again and again meanwhile.
        repeat(20) {
            question.raise("home")
            delay(10.seconds)
        }
        assertEquals(1, screen.times)
        assertTrue(screen.isThere)
    }

    @Test
    fun itIsTakenBackOnceTheHelperRuns() = runTest {
        val question = question()
        question.raise("home")
        delay(1.minutes)
        assertTrue(screen.isThere)
        runs.value = true
        question.engineRuns()
        assertFalse(screen.isThere)
        // Nobody answered, so it is asked again when it matters again.
        runs.value = false
        question.raise("home")
        delay(1.minutes)
        assertEquals(2, screen.times)
    }

    @Test
    fun aQuestionThePersonPutAsideStaysAway() = runTest {
        val question = question()
        question.raise("home")
        delay(1.minutes)
        screen.isThere = false
        runs.value = true
        question.engineRuns()
        runs.value = false
        question.raise("home")
        delay(1.minutes)
        assertEquals(1, screen.times)
    }

    @Test
    fun itAsksAboutTheWifiThePhoneIsOn() = runTest {
        val question = question()
        question.raise("home")
        delay(5.seconds)
        here = "office"
        question.raise("office")
        delay(20.seconds)
        assertEquals(0, screen.times)
        delay(1.minutes)
        assertEquals(1, screen.times)
        assertTrue(known.untold("home"))
        assertFalse(known.untold("office"))
    }

    @Test
    fun aWifiAllowedMeanwhileIsNotAskedAbout() = runTest {
        val question = question()
        question.raise("home")
        delay(5.seconds)
        known.learn("home", true)
        delay(1.minutes)
        assertEquals(0, screen.times)
    }
}
