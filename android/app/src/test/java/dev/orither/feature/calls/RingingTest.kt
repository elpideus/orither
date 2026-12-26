package dev.orither.feature.calls

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class RingingTest {
    @Test
    fun aCallThatMakesNoSoundForLongIsOverWhateverItsNotificationSays() {
        var now = 0L
        val leftovers = Leftovers { now }
        val calls = setOf("app:ada")
        // Nobody has picked up yet, or the line is quiet for a moment.
        assertEquals(emptySet(), leftovers.among(calls, sound = false))
        now = SILENT_FOR_MS
        assertEquals(emptySet(), leftovers.among(calls, sound = false))
        now += 1
        assertEquals(calls, leftovers.among(calls, sound = false))
        // It was a call after all.
        assertEquals(emptySet(), leftovers.among(calls, sound = true))
        // The phone slept through the end of it, and looks again hours later.
        now += 9 * 3_600_000L
        assertEquals(calls, leftovers.among(calls, sound = false))
    }

    @Test
    fun aNewCallStartsAnewWhereAnotherWasOver() {
        var now = 0L
        val leftovers = Leftovers { now }
        leftovers.among(setOf("app:ada"), sound = false)
        now = SILENT_FOR_MS + 1
        assertEquals(setOf("app:ada"), leftovers.among(setOf("app:ada", "app:grace"), sound = false))
        leftovers.among(emptySet(), sound = false)
        assertEquals(emptySet(), leftovers.among(setOf("app:ada"), sound = false))
    }

    @Test
    fun buttonsAreReadInSeveralLanguages() {
        assertEquals(Act.ANSWER, actOf("Answer", 0))
        assertEquals(Act.ANSWER, actOf("RISPONDI", 0))
        assertEquals(Act.ANSWER, actOf("Répondre", 0))
        assertEquals(Act.ANSWER, actOf("接听", 0))
        assertEquals(Act.DECLINE, actOf("Decline", 0))
        assertEquals(Act.DECLINE, actOf("Rifiuta", 0))
        assertEquals(Act.DECLINE, actOf("Отклонить", 0))
        assertEquals(Act.HANG_UP, actOf("Hang up", 0))
        assertEquals(Act.HANG_UP, actOf("End call", 0))
        assertEquals(Act.HANG_UP, actOf("Beenden", 0))
    }

    @Test
    fun wordsInsideOtherWordsDoNotCount() {
        assertNull(actOf("Send message", 0))
        assertNull(actOf("Mute", 0))
        assertNull(actOf(null, 0))
    }

    @Test
    fun aCallButtonWithoutAKnownTitleAnswers() {
        assertEquals(Act.ANSWER, actOf("✓", 10))
        assertEquals(Act.DECLINE, actOf("Decline", 10))
    }

    @Test
    fun aCallStyleIsAlwaysACall() {
        assertTrue(isCall(null, "android.app.Notification\$CallStyle", 0, ongoing = false, urgent = false))
        assertTrue(isCall(null, null, 1, ongoing = false, urgent = false))
    }

    @Test
    fun aPlainCallNotificationMustStayOrRing() {
        assertTrue(isCall("call", null, 0, ongoing = true, urgent = false))
        assertTrue(isCall("call", null, 0, ongoing = false, urgent = true))
        // A missed call can be marked a call too, but it can be swiped away and never rang through the screen.
        assertFalse(isCall("call", null, 0, ongoing = false, urgent = false))
        assertFalse(isCall("msg", null, 0, ongoing = true, urgent = true))
    }

    @Test
    fun theStyleSaysWhetherItRings() {
        assertEquals(RINGING, callState(1, setOf(Act.DECLINE)))
        assertEquals(ACTIVE, callState(2, setOf(Act.ANSWER)))
        assertEquals(RINGING, callState(0, setOf(Act.ANSWER, Act.DECLINE)))
        assertEquals(ACTIVE, callState(0, setOf(Act.HANG_UP)))
    }

    @Test
    fun videoCallsSayVideo() {
        assertTrue(mentionsVideo("Incoming video call"))
        assertTrue(mentionsVideo("Videochiamata in arrivo"))
        assertTrue(mentionsVideo("Videollamada entrante"))
        assertFalse(mentionsVideo("Incoming voice call"))
    }
}
