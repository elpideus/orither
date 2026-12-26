package dev.orither.feature.notifications

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ListeningTest {
    private val now = 1_000_000_000L
    private val before = now - 60_000

    @Test
    fun nothingWasMissedWhereBothSidesAgree() {
        val both = mapOf("mail" to before, "call" to before)
        assertEquals(Missed(emptySet(), emptySet()), missed(both, both, now))
    }

    @Test
    fun whatWentWhatCameAndWhatChangedIsFound() {
        val known = mapOf("call" to before, "mail" to before, "chat" to before - 1)
        val there = mapOf("mail" to before, "chat" to before, "news" to before)
        assertEquals(Missed(gone = setOf("call"), came = setOf("chat", "news")), missed(known, there, now))
    }

    @Test
    fun oneThatCameJustNowIsLeftToAndroidToTell() {
        assertEquals(Missed(emptySet(), emptySet()), missed(emptyMap(), mapOf("chat" to now - 500), now))
    }

    @Test
    fun onlyWhatIsNewCallsForAttention() {
        assertFalse(isLate(before, now))
        assertTrue(isLate(now - 3_600_000, now))
    }
}
