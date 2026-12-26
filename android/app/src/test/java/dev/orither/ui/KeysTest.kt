package dev.orither.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class KeysTest {
    @Test
    fun `keys are all as wide as each other where their words fit`() {
        assertEquals(listOf(60, 60, 60), shares(listOf(20, 30, 60), 180))
    }

    @Test
    fun `a long word takes what the short ones have left`() {
        assertEquals(listOf(30, 40, 110), shares(listOf(20, 30, 100), 180))
    }

    @Test
    fun `with too little room they never take more than there is`() {
        assertEquals(listOf(10, 15), shares(listOf(20, 30), 25))
        assertEquals(listOf(0, 0), shares(listOf(20, 30), 0))
    }

    @Test
    fun theButtonsAtTheSideKeepTheirSizeWhereThereIsRoom() {
        assertEquals(SideButtons(48, 8), sideButtons(3, room = 160, full = 48, gap = 8))
    }

    @Test
    fun aKeyboardThatLeavesTooLittleRoomTakesTheSameFromEachButton() {
        assertEquals(SideButtons(42, 4), sideButtons(3, room = 134, full = 48, gap = 8))
        assertEquals(SideButtons(0, 4), sideButtons(3, room = 0, full = 48, gap = 8))
    }
}
