package dev.orither.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CropTest {
    private val wide = Extent(1600, 900)
    private val tall = Extent(900, 1600)

    @Test
    fun `it begins with the middle of the picture`() {
        assertEquals(Triple(350, 0, 900), View().square(wide))
        assertEquals(Triple(0, 350, 900), View().square(tall))
        assertEquals(Triple(0, 0, 1), View().square(Extent(1, 1)))
        assertEquals(Triple(0, 0, 1), View().square(Extent(1, 1600)).copy(second = 0))
    }

    @Test
    fun `the window is never empty`() {
        assertEquals(Triple(0, 0, 900), View().moved(wide, 99f, 99f).square(wide))
        assertEquals(Triple(700, 0, 900), View().moved(wide, -99f, -99f).square(wide))
        for (zoom in listOf(0.1f, 1f, 3f, 99f)) for (way in listOf(-9f, -0.3f, 0f, 0.3f, 9f)) {
            val (left, top, side) = View().zoomed(tall, zoom).moved(tall, way, -way).square(tall)
            assertTrue("$zoom $way", left >= 0 && top >= 0 && left + side <= tall.width && top + side <= tall.height && side >= 900 / 7)
        }
    }

    @Test
    fun `the picture follows the finger`() {
        // To the right by a tenth of the window: what is left of the middle comes into it.
        assertEquals(350 - 90, View().moved(wide, 0.1f, 0f).square(wide).first)
    }

    @Test
    fun `the point between two fingers stays where it is`() {
        val before = View().zoomed(wide, 2f)
        val after = before.zoomed(wide, 3f, 0.4f, -0.2f)
        fun under(view: View) = wide.half(view.zoom).let { (x, y) -> view.x + 0.8f * x to view.y - 0.4f * y }
        assertEquals(under(before).first, under(after).first, 0.0001f)
        assertEquals(under(before).second, under(after).second, 0.0001f)
    }
}
