package dev.orither.ui

import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job

/** The way between the pages, with the frames made here instead of by a screen. */
class TravelTest {
    /** Over before it starts, so that nothing plays by itself. */
    private val nobody = CoroutineScope(Job().apply { cancel() })
    private val travel = Travel(0, 4)

    private fun frames(count: Int, each: () -> Unit = {}) = repeat(count) {
        travel.move(FRAME)
        each()
    }

    private fun settle(): Int {
        var frames = 1
        while (travel.move(FRAME)) check(frames++ < 600) { "it never stands still" }
        return frames
    }

    @Test
    fun theFootInFrontGoesAhead() {
        travel.go(1, nobody)
        var longest = 0f
        var furthest = 0f
        frames(60) {
            longest = maxOf(longest, travel.right - travel.left)
            furthest = maxOf(furthest, travel.right)
        }
        assertTrue(longest in 0.15f..0.6f, "it stretches on the way, by $longest pages")
        assertTrue(furthest in 1.001f..1.05f, "it goes a trace too far, to $furthest")
        settle()
        assertEquals(1f, travel.left)
        assertEquals(1f, travel.right)
        assertEquals(setOf(1), travel.shown)
    }

    @Test
    fun itIsThereInHalfASecond() {
        travel.go(3, nobody)
        frames(30)
        assertTrue(abs(travel.left - 3) < 0.05f && abs(travel.right - 3) < 0.05f && abs(travel.position - 3) < 0.05f)
        assertTrue(settle() < 40)
    }

    @Test
    fun noPageBetweenFliesPast() {
        travel.go(3, nobody)
        assertEquals(setOf(0, 3), travel.shown)
        assertEquals(1f, travel.offset(3))
        frames(6) { assertEquals(setOf(0, 3), travel.shown) }
    }

    /** Turned round on the way it neither jumps nor stops first. */
    @Test
    fun itTurnsRoundFromWhereItIs() {
        travel.go(2, nobody)
        frames(8)
        val before = listOf(travel.left, travel.right, travel.position, travel.offset(0), travel.offset(2))
        travel.go(0, nobody)
        assertEquals(before, listOf(travel.left, travel.right, travel.position, travel.offset(0), travel.offset(2)))
        val at = travel.right
        travel.move(0.002f)
        assertTrue(travel.right > at, "it still goes on for a moment")
        settle()
        assertEquals(0f, travel.position)
    }

    @Test
    fun aPageBetweenTwoInSightComesUpInPlaceOfOne() {
        travel.go(2, nobody)
        frames(5)
        val there = travel.offset(2)
        travel.go(1, nobody)
        assertEquals(there, travel.offset(1))
        assertEquals(there, travel.offset(2))
        assertEquals(0f, travel.alpha(1, 0.85f))
        settle()
        assertEquals(setOf(1), travel.shown)
        assertEquals(0f, travel.offset(1))
    }

    @Test
    fun itFollowsTheFinger() {
        travel.hold(nobody)
        travel.drag(0.5f)
        assertEquals(0.5f, travel.position)
        frames(60)
        assertEquals(0.5f, travel.left, 0.01f)
        assertEquals(0.5f, travel.right, 0.01f)
        assertEquals(0, travel.current, "nothing is decided while the finger is down")
        assertFalse(travel.letGo(-0.5f), "back to where it came from")
        settle()
        assertEquals(0f, travel.position)
    }

    @Test
    fun aFlickIsEnough() {
        travel.hold(nobody)
        travel.drag(0.15f)
        val at = travel.position
        assertTrue(travel.letGo(3f))
        travel.move(0.002f)
        assertEquals(at + 3f * 0.002f, travel.position, 0.002f, "the page goes on as fast as the finger went")
        settle()
        assertEquals(1, travel.current)
    }

    @Test
    fun beyondTheEndsItGivesWayLess() {
        travel.hold(nobody)
        travel.drag(-0.1f)
        travel.drag(-0.5f)
        assertTrue(travel.position in -0.35f..-0.15f)
        assertFalse(travel.letGo(-5f))
        settle()
        assertEquals(0f, travel.position)
    }

    /** Whatever is asked for, whenever: nothing jumps, and it ends where it was sent last. */
    @Test
    fun nothingJumps() {
        val random = kotlin.random.Random(7)
        repeat(400) {
            val to = random.nextInt(4)
            val before = travel.left to travel.right
            travel.go(to, nobody)
            assertEquals(before, travel.left to travel.right)
            frames(random.nextInt(1, 25)) {
                assertTrue(travel.shown.contains(travel.current))
                assertTrue(travel.position in -0.2f..3.2f)
            }
            assertEquals(to, travel.current)
        }
        settle()
        assertEquals(travel.current.toFloat(), travel.position)
    }

    @Test
    fun withoutMotionItIsThereAtOnce() {
        travel.calm = true
        travel.go(3, nobody)
        assertEquals(3f, travel.left)
        assertEquals(3f, travel.right)
        assertEquals(1f, travel.alpha(3, 0.85f))
        assertEquals(setOf(3), travel.shown)
        travel.hold(nobody)
        travel.drag(-0.6f)
        travel.move(0.01f)
        assertEquals(2.4f, travel.left, 0.01f)
        assertTrue(travel.letGo(0f))
        assertEquals(2f, travel.left)
        assertEquals(setOf(2), travel.shown)
    }

    private companion object {
        const val FRAME = 1 / 60f
    }
}
