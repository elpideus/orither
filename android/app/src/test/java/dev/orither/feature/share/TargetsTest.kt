package dev.orither.feature.share

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class TargetsTest {
    private var made = 0
    private fun Map<String, Target>.only(vararg computers: String) = onlyOf(computers.toList()) { "key ${made++}" }

    @Test
    fun aComputerKeepsItsKeyForAsLongAsItIsLinked() {
        val both = emptyMap<String, Target>().only("a", "b")
        assertEquals(both.getValue("a"), both.only("a", "c")["a"])
        assertEquals(setOf("a", "c"), both.only("a", "c").keys)
        // Linked anew it is another one: what still has the old key leads nowhere.
        assertNotEquals(both.getValue("b").key, both.only("a").only("a", "b").getValue("b").key)
    }

    @Test
    fun theMostUsedComesFirstAndWhatWasLongAgoCountsForLess() {
        var known = emptyMap<String, Target>().only("old", "new")
        repeat(4) { known = known.used("old") }
        known = known.used("new")
        assertEquals("old", known.maxBy { it.value.score }.key)
        repeat(3) { known = known.used("new") }
        assertEquals("new", known.maxBy { it.value.score }.key)
    }
}
