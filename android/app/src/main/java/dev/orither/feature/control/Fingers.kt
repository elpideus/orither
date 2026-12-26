package dev.orither.feature.control

import kotlin.math.abs
import kotlin.math.sign

/** A place on the phone's screen, in whole pixels: a piece must start exactly where the one before it ended. */
internal data class Place(val x: Int, val y: Int)

/** What one finger does during one piece of a gesture. */
internal data class Piece(
    /** Which finger, by a number no other had. */
    val finger: Int,
    val from: Place,
    val to: Place,
    /** It touches the screen as this piece starts. */
    val starts: Boolean,
    /** It lets go as this piece ends. */
    val ends: Boolean,
)

/**
 * Turns touches that come one by one into the gestures Android lets an accessibility service make.
 *
 * Android takes a gesture whole, so a finger still on its way becomes many short ones, each going
 * on where the last ended. Only one is on its way at a time: Android puts a second behind the
 * first, and a finger fed that way falls further and further behind. So while one piece runs, the
 * moves that arrive are merged, and the next piece goes straight to the newest place.
 *
 * Knows no Android and no clock, so it can be tested. [next] gives the next piece for all fingers.
 */
internal class Fingers {
    private class Finger(val number: Int, val pointer: Long, var at: Place) {
        var to = at
        var down = false
        var lifted = false

        /** The part of its way that it goes in one piece. */
        var pace = 1f
    }

    private val fingers = mutableListOf<Finger>()
    private var count = 0

    val idle: Boolean get() = fingers.isEmpty()

    /** [pointer] touches the screen at [at]. With a [pace] below 1 it eases towards where it is moved. */
    fun down(pointer: Long, at: Place, pace: Float = 1f) {
        // The computer never says "down" twice, but a message can get lost.
        up(pointer)
        fingers += Finger(count++, pointer, at).also { it.pace = pace }
    }

    fun move(pointer: Long, to: Place) {
        held(pointer)?.to = to
    }

    fun up(pointer: Long) {
        held(pointer)?.lifted = true
    }

    fun releaseAll() = fingers.forEach { it.lifted = true }

    /** Where [pointer] is on its way to, while it touches the screen. */
    fun goal(pointer: Long): Place? = held(pointer)?.to

    /** Whether [pointer] has arrived there. */
    fun arrived(pointer: Long): Boolean = held(pointer)?.let { it.down && it.at == it.to } != false

    private fun held(pointer: Long) = fingers.lastOrNull { it.pointer == pointer && !it.lifted }

    /**
     * What every finger does next, to be made as one gesture, or empty when nothing changed. Those
     * on the screen are all in it, as Android ends a gesture that leaves one out.
     */
    fun next(): List<Piece> {
        val now = fingers.filterIndexed { index, finger ->
            // One that touches again waits until it has let go of the screen.
            finger.down || fingers.take(index).none { it.pointer == finger.pointer }
        }
        if (now.none { !it.down || it.lifted || it.at != it.to }) return emptyList()
        return now.map { finger ->
            val to = if (finger.lifted) finger.to else eased(finger)
            val piece = Piece(finger.number, finger.at, to, starts = !finger.down, ends = finger.lifted)
            finger.at = to
            finger.down = true
            if (finger.lifted) fingers -= finger
            piece
        }
    }

    private fun eased(finger: Finger) = Place(
        eased(finger.at.x, finger.to.x, finger.pace),
        eased(finger.at.y, finger.to.y, finger.pace),
    )

    private fun eased(from: Int, to: Int, pace: Float): Int {
        val left = to - from
        val step = (left * pace).toInt()
        return if (abs(step) < NEAR) to else from + step
    }

    /** Android dropped the gesture, as it does when a real finger touches the screen: all of them are off it. */
    fun dropped() {
        fingers.removeAll { it.down }
    }

    private companion object {
        /** So near its goal, a finger goes there at once. */
        const val NEAR = 6
    }
}

/**
 * The wheel as a finger that drags: it touches at the mouse, follows each notch, and lets go once
 * the wheel rests, which scrolls anything that a finger does. A finger that rests before it lets
 * go leaves no swing behind.
 */
internal class Wheel(
    private val fingers: Fingers,
    /** How far a finger goes for one notch. */
    private val notch: Float,
    /** How far a finger goes before Android takes it for a drag. */
    private val slop: Int,
    private val width: () -> Int,
    private val height: () -> Int,
) {
    private var mouse = Place(0, 0)
    private var leftX = 0f
    private var leftY = 0f

    /** The wheel turned at [at], by this many notches: up and right are positive. */
    fun turn(at: Place, horizontal: Float, vertical: Float) {
        // Scrolling up shows what is above, which a finger does by pulling down.
        leftX -= horizontal * notch
        leftY += vertical * notch
        mouse = at
        pull()
    }

    /** Takes the finger on, when the screen's edge kept it from going all the way. */
    fun carryOn() {
        if (fingers.goal(POINTER) != null && fingers.arrived(POINTER) && (leftX != 0f || leftY != 0f)) {
            fingers.up(POINTER)
            pull()
        }
    }

    private fun pull() {
        val from = fingers.goal(POINTER) ?: Place(inside(mouse.x, width()), inside(mouse.y, height())).also {
            fingers.down(POINTER, it, PACE)
            // The first of the way only shows Android that this is no tap.
            if (leftX != 0f) leftX += slop * leftX.sign
            if (leftY != 0f) leftY += slop * leftY.sign
        }
        val to = Place(inside(from.x + leftX.toInt(), width()), inside(from.y + leftY.toInt(), height()))
        leftX = rest(leftX, to.x - from.x)
        leftY = rest(leftY, to.y - from.y)
        fingers.move(POINTER, to)
    }

    /** What is left of a way, without the part of a pixel that would keep a finger busy for ever. */
    private fun rest(way: Float, gone: Int): Float = (way - gone).takeIf { abs(it) >= 1 } ?: 0f

    /** The wheel rests: the finger lets go. */
    fun rested() {
        leftX = 0f
        leftY = 0f
        fingers.up(POINTER)
    }

    private fun inside(at: Int, side: Int): Int = at.coerceIn(side / EDGE, side - side / EDGE)

    private companion object {
        /** No pointer of scrcpy's has this number. */
        const val POINTER = Long.MIN_VALUE
        const val PACE = 0.4f

        /** The part of a side that is its edge, where Android takes a drag for itself. */
        const val EDGE = 12
    }
}
