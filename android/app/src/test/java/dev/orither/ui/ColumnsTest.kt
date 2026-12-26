package dev.orither.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ColumnsTest {
    private val place = KeptPlace()

    /** A card, what happens now, the quick actions and what the computer can use, under each other. */
    private fun upright(scrolled: Int) = place.laidOut(360, scrolled, intArrayOf(60, 150, 260, 380), intArrayOf(80, 100, 110, 400)) { true }

    /** The same with the second and the last of them in a column of their own. */
    private fun onItsSide(scrolled: Int) = place.laidOut(700, scrolled, intArrayOf(40, 40, 130, 160), intArrayOf(80, 110, 110, 300)) { it % 2 == 0 }

    @Test
    fun `what is at the top stays there as the phone is turned`() {
        upright(0)
        upright(315)
        onItsSide(315)
        // Halfway down the quick actions, before and after.
        assertEquals(185, place.goal?.at)
    }

    @Test
    fun `it goes back to where it was, also when it could not go as far on its side`() {
        upright(0)
        upright(315)
        onItsSide(315)
        place.arrived(120)
        onItsSide(120)
        upright(120)
        assertEquals(315, place.goal?.at)
    }

    @Test
    fun `what was scrolled to meanwhile counts`() {
        upright(0)
        upright(315)
        onItsSide(315)
        place.arrived(185)
        onItsSide(80)
        upright(80)
        assertEquals(100, place.goal?.at)
    }

    @Test
    fun `a turn in several steps is one turn`() {
        upright(0)
        upright(315)
        onItsSide(315)
        place.laidOut(660, 200, intArrayOf(40, 40, 130, 160), intArrayOf(80, 110, 130, 300)) { it % 2 == 0 }
        assertEquals(195, place.goal?.at)
    }

    @Test
    fun `a page at its top stays there`() {
        upright(0)
        onItsSide(0)
        assertNull(place.goal)
    }

    @Test
    fun `a page that only grows is left alone`() {
        upright(200)
        place.laidOut(360, 200, intArrayOf(60, 150, 360, 480), intArrayOf(80, 200, 110, 400)) { true }
        assertNull(place.goal)
    }

    @Test
    fun `the bar goes where the picture gets larger`() {
        val wide = 16f / 9
        assertTrue(largerBesideBar(800f, 360f, 48f, wide))
        assertFalse(largerBesideBar(360f, 800f, 48f, wide))
        assertFalse(largerBesideBar(1280f, 800f, 48f, wide))
        assertTrue(largerBesideBar(1280f, 800f, 48f, 9f / 16))
    }
}
