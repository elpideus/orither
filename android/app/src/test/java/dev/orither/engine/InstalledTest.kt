package dev.orither.engine

import org.junit.Assert.assertEquals
import org.junit.Test

class InstalledTest {
    /** How many looks it takes until the engine ends, when the app is there as [looks] says, and then gone. */
    private fun looksUntilTheEnd(vararg looks: Boolean): Int {
        var looked = 0
        untilRemoved({ looks.getOrElse(looked++) { false } }, pause = {})
        return looked
    }

    @Test
    fun theEngineEndsOnceTheAppIsGone() {
        assertEquals(1 + LOOKS_MISSING, looksUntilTheEnd(true))
        assertEquals(4 + LOOKS_MISSING, looksUntilTheEnd(true, true, true, true))
    }

    @Test
    fun anAppThatIsBackSoonWasOnlyUpdated() {
        val away = Array(LOOKS_MISSING - 1) { false }.toBooleanArray()
        assertEquals(1 + 2 * LOOKS_MISSING + LOOKS_MISSING, looksUntilTheEnd(true, *away, true, *away, true))
    }

    @Test
    fun anAppThatWasNeverSeenIsNotGone() {
        val never = BooleanArray(10 * LOOKS_MISSING)
        assertEquals(never.size + 1 + LOOKS_MISSING, looksUntilTheEnd(*never, true))
    }
}
