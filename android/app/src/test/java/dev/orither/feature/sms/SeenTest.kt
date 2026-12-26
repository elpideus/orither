package dev.orither.feature.sms

import java.io.File
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

private const val NOW = 1_000_000L

class SeenTest {
    private val file = File.createTempFile("texts-seen", ".json").apply { delete() }
    private val seen = Seen(file)

    @AfterTest
    fun tidy() {
        file.delete()
    }

    private fun stored(id: String, number: String, text: String, time: Long = NOW, group: Boolean = false) =
        Stored(id, number, group, Line(text, time, incoming = true))

    private fun settle(vararg stored: Stored) = seen.settle(stored.toList()) { one, other -> one == other }

    private fun waiting(thread: String, vararg times: Long = longArrayOf(NOW)) = seen.unseen(thread, times.toList())

    @Test
    fun onlyWhatCameAfterTheLastTextSeenIsUnread() {
        assertEquals(3, waiting("1", 10, 20, 30))
        assertTrue(seen.saw("1", 20))
        assertFalse(seen.saw("1", 10))
        assertEquals(1, waiting("1", 10, 20, 30))
        assertEquals(1, waiting("2", 10))
    }

    @Test
    fun itIsStillSeenAfterAnotherStart() {
        seen.saw("1", 20)
        assertEquals(1, Seen(file).unseen("1", listOf(10, 20, 30)))
    }

    @Test
    fun aNotificationPutAwayIsSeenInTheConversationWithItsText() {
        seen.putAway(Newest("Lunch?", NOW, "Maria"))
        // The store has it a moment later than the notification.
        settle(stored("1", "5550101", "Lunch?", NOW + 900), stored("2", "5550102", "Dinner?"))
        assertEquals(0, waiting("1", NOW + 900))
        assertEquals(1, waiting("2"))
    }

    @Test
    fun theSameWordsFromTwoPeopleGoByTheNumber() {
        seen.putAway(Newest("Ok", NOW, "5550102"))
        settle(stored("1", "5550101", "Ok"), stored("2", "5550102", "Ok"))
        assertEquals(1, waiting("1"))
        assertEquals(0, waiting("2"))
    }

    @Test
    fun aTextThatCameAfterTheNotificationWentIsUnread() {
        seen.putAway(Newest("Lunch?", NOW, "5550101"))
        settle(stored("1", "5550101", "Or dinner?", NOW + 60_000))
        assertEquals(1, waiting("1", NOW, NOW + 60_000))
    }

    @Test
    fun wordsThatAndroidHidesGoByWhenTheyCame() {
        seen.putAway(Newest(text = null, NOW, address = null))
        settle(stored("1", "5550101", "Lunch?", NOW - 60_000), stored("2", "MyBank", "Your code is 482913", NOW - 700))
        assertEquals(1, waiting("1", NOW - 60_000))
        assertEquals(0, waiting("2", NOW - 700))
    }

    @Test
    fun whatNoConversationIsCertainToHaveStaysUnread() {
        seen.putAway(Newest("Ok", NOW, address = null))
        settle(stored("1", "5550101", "Ok"), stored("2", "5550102", "Ok"))
        assertEquals(1, waiting("1"))
        assertEquals(1, waiting("2"))
    }
}
