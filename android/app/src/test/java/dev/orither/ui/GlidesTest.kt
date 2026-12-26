package dev.orither.ui

import androidx.compose.runtime.BroadcastFrameClock
import androidx.compose.ui.unit.IntOffset
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GlidesTest {
    private val clock = BroadcastFrameClock()
    private val scope = CoroutineScope(Job() + Dispatchers.Unconfined + clock)
    private var animated = true
    private val glides = Glides(scope) { animated }

    @After
    fun done() = scope.coroutineContext[Job]!!.cancel()

    /** Lays out [rows], each 50 high, under each other. */
    private fun lay(vararg rows: String, width: Int = 360, enter: IntOffset? = null): Map<String, Glides.Glide> {
        glides.begin(width, rows.toList(), enter)
        return rows.withIndex().associate { (index, key) -> key to glides.place(key, index * 50) }
    }

    private fun settle() = repeat(200) { clock.sendFrame(it * 16_000_000L) }

    @Test
    fun `at first everything stands where it belongs`() {
        assertTrue(lay("a", "b").values.all { it.late == 0f && it.shows == 1f })
    }

    @Test
    fun `what is under a new row starts where it was, and the new one only shows`() {
        lay("a", "b")
        val now = lay("new", "a", "b")
        assertEquals(listOf(0f, -50f, -50f), now.values.map { it.late })
        assertEquals(listOf(0f, 1f, 1f), now.values.map { it.shows })
        settle()
        assertTrue(now.values.all { it.late == 0f && it.shows == 1f })
    }

    @Test
    fun `what is under a row that went closes up`() {
        lay("a", "b", "c")
        assertEquals(listOf(0f, 50f), lay("a", "c").values.map { it.late })
    }

    @Test
    fun `a row that has to turn round starts from where it is by now`() {
        lay("a", "b")
        lay("new", "a", "b")
        assertEquals(0f, lay("a", "b").getValue("a").late)
    }

    @Test
    fun `nothing moves as the phone is turned`() {
        lay("a", "b")
        assertTrue(lay("b", "a", width = 700).values.all { it.late == 0f && it.shows == 1f })
    }

    @Test
    fun `a page that opens comes in from its side, once`() {
        val from = IntOffset(56, 0)
        assertTrue(lay("a", "b", enter = from).values.all { it.aside == 56f && it.shows == 0f })
        settle()
        assertTrue(lay("a", "b", enter = from).values.all { it.aside == 0f && it.shows == 1f })
    }

    @Test
    fun `with animations removed everything is there at once`() {
        animated = false
        assertTrue(lay("a", enter = IntOffset(56, 0)).values.all { it.aside == 0f && it.shows == 1f })
        assertTrue(lay("new", "a").values.all { it.late == 0f && it.shows == 1f })
    }
}
