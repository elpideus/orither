package dev.orither.feature.control

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class FingersTest {
    private val fingers = Fingers()
    private val a = Place(100, 100)
    private val b = Place(100, 200)
    private val c = Place(300, 400)

    @Test
    fun aTapIsOnePieceWhenBothItsHalvesAreThere() {
        fingers.down(-1, a)
        fingers.up(-1)
        assertEquals(listOf(Piece(0, a, a, starts = true, ends = true)), fingers.next())
        assertTrue(fingers.idle)
        assertEquals(emptyList(), fingers.next())
    }

    @Test
    fun aHeldFingerAsksForNothingUntilItMoves() {
        fingers.down(-1, a)
        assertEquals(listOf(Piece(0, a, a, starts = true, ends = false)), fingers.next())
        assertEquals(emptyList(), fingers.next())
        fingers.up(-1)
        assertEquals(listOf(Piece(0, a, a, starts = false, ends = true)), fingers.next())
    }

    @Test
    fun movesThatWaitAreMergedAndEachPieceGoesOnWhereTheLastEnded() {
        fingers.down(-1, a)
        fingers.next()
        fingers.move(-1, b)
        fingers.move(-1, Place(150, 250))
        fingers.move(-1, c)
        assertEquals(listOf(Piece(0, a, c, starts = false, ends = false)), fingers.next())
        fingers.move(-1, b)
        fingers.up(-1)
        assertEquals(listOf(Piece(0, c, b, starts = false, ends = true)), fingers.next())
    }

    @Test
    fun aSecondTapWaitsUntilTheFirstHasLetGo() {
        fingers.down(-1, a)
        fingers.next()
        fingers.up(-1)
        fingers.down(-1, b)
        fingers.up(-1)
        assertEquals(listOf(Piece(0, a, a, starts = false, ends = true)), fingers.next())
        assertEquals(listOf(Piece(1, b, b, starts = true, ends = true)), fingers.next())
    }

    @Test
    fun aPinchKeepsBothFingersInEveryPiece() {
        fingers.down(1, a)
        fingers.next()
        fingers.down(2, c)
        assertEquals(listOf(Piece(0, a, a, false, false), Piece(1, c, c, true, false)), fingers.next())
        fingers.move(2, b)
        assertEquals(listOf(Piece(0, a, a, false, false), Piece(1, c, b, false, false)), fingers.next())
        fingers.up(1)
        assertEquals(listOf(Piece(0, a, a, false, true), Piece(1, b, b, false, false)), fingers.next())
        assertEquals(emptyList(), fingers.next())
    }

    @Test
    fun aRealTouchTakesTheFingersOffButNotTheTapThatWaits() {
        fingers.down(-1, a)
        fingers.next()
        fingers.dropped()
        fingers.move(-1, b)
        fingers.up(-1)
        assertEquals(emptyList(), fingers.next())
        fingers.down(-1, c)
        fingers.up(-1)
        assertEquals(1, fingers.next().size)
    }

    private fun wheel() = Wheel(fingers, notch = 100f, slop = 20, width = { 1200 }, height = { 2400 })

    /** Takes pieces until nothing is left to do, and gives the last. */
    private fun settle(wheel: Wheel): List<Piece> {
        val all = mutableListOf<Piece>()
        repeat(200) {
            val next = fingers.next()
            if (next.isEmpty()) return all
            all += next
            wheel.carryOn()
        }
        error("a wheel that never rests")
    }

    @Test
    fun theWheelPullsTheScreenTheWayAFingerWould() {
        val wheel = wheel()
        wheel.turn(Place(600, 1200), 0f, 1f)
        val pieces = settle(wheel)
        assertEquals(Place(600, 1200), pieces.first().from)
        assertEquals(Place(600, 1320), pieces.last().to)
        assertTrue(pieces.size > 3, "it eases there")
        // One more notch, while the finger is still down, needs no new start.
        wheel.turn(Place(600, 1200), 0f, -1f)
        assertEquals(Place(600, 1220), settle(wheel).last().to)
        wheel.rested()
        assertTrue(fingers.next().single().ends)
        assertTrue(fingers.idle)
    }

    @Test
    fun aLongScrollTakesAnotherPullAtTheEdge() {
        val wheel = wheel()
        wheel.turn(Place(600, 1200), 0f, -15f)
        val pieces = settle(wheel)
        assertEquals(2, pieces.count { it.starts })
        assertTrue(pieces.all { it.to.y >= 200 })
        val pulled = pieces.sumOf { it.from.y - it.to.y }
        assertEquals(1500 + 2 * 20, pulled)
    }

    @Test
    fun aTurnToTheRightPullsLeft() {
        val wheel = wheel()
        wheel.turn(Place(600, 1200), 1f, 0f)
        assertEquals(Place(480, 1200), settle(wheel).last().to)
    }
}
