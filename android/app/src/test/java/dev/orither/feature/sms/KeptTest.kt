package dev.orither.feature.sms

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class KeptTest {
    private val ways = KeptWays<String>()

    @Test
    fun aConversationReadOnAComputerCanStillBeAnswered() {
        ways.keep("4", Kept("5550101", "new:4", "maria"))
        assertEquals("maria", ways.of("4", "5550101")?.way)
        assertNull(ways.of("5", "5550101"))
        assertNull(ways.of(null, "5550101"))
        // Android's store may give a conversation's id to another one later.
        assertNull(ways.of("4", "5550102"))
    }

    @Test
    fun aWayThatAnotherNotificationHasNowLeadsThere() {
        ways.keep("4", Kept("5550101", "new:4", "the app's only one"))
        ways.keep("5", Kept("5550102", "new:5", "john"))
        ways.shown("the app's only one")
        assertNull(ways.of("4", "5550101"))
        assertEquals("john", ways.of("5", "5550102")?.way)
    }

    @Test
    fun theOnesReadLongestAgoGo() {
        repeat(60) { ways.keep("$it", Kept("555010$it", "new:$it", "$it")) }
        ways.keep("10", Kept("55501010", "new:10", "again"))
        ways.keep("60", Kept("55501060", "new:60", "60"))
        assertNull(ways.of("9", "5550109"))
        assertEquals("again", ways.of("10", "55501010")?.way)
        assertNull(ways.of("11", "55501011"))
    }
}
