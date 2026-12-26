package dev.orither.ui

import androidx.compose.ui.MotionDurationScale
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** How hard something is pulled to where it belongs, and how much holds it back, for a mass of 1. */
private class Spring(val stiffness: Float, val damping: Float)

private val PAGES = Spring(300f, 32f)

/** The foot of the bump in front goes ahead and the other comes after, which is what stretches it. */
private val FRONT = Spring(520f, 36f)
private val REAR = Spring(210f, 26f)

/** Something on a spring: where it is, and how fast it goes, which it keeps whatever pulls it next. */
private class Weight(at: Float) {
    var at by mutableFloatStateOf(at)
    var speed = 0f

    fun pull(spring: Spring, to: Float, seconds: Float) {
        speed += (spring.stiffness * (to - at) - spring.damping * speed) * seconds
        at += speed * seconds
    }

    fun rest(to: Float) {
        at = to
        speed = 0f
    }

    fun isAt(to: Float) = abs(at - to) + abs(speed) < STILL
}

/** Too little to see, in pages. */
private const val STILL = 0.001f

/** Short enough for the springs to be true whatever the screen's rate. */
private const val STEP_S = 0.002f

/** The longest a frame counts for: after a hitch the motion goes on from where it was seen last. */
private const val FRAME_S = 0.032f

/** How far ahead of its release a swipe is taken to end, in seconds. */
private const val CARRY_S = 0.22f

/** How much of the finger's way counts beyond the first and the last page. */
private const val BEYOND = 0.3f

/** How long one page takes to fade into another that comes up in its place. */
private const val FADE_S = 0.15f

/**
 * The way between the app's [count] pages, and the bump of the bar that goes along it.
 *
 * The pages stand next to each other on a strip that slides past. For a page further away the ones
 * between are taken out, so that none of them flies past the eye. The bump goes its own way to where
 * the finger or a tap wants it: its [left] and [right] foot are two springs. All of it can be caught,
 * turned round or sent elsewhere at any moment and goes on from where it is, as fast as it was.
 *
 * What moves is read while drawing only. [current] and [shown] change when a move begins or ends.
 */
internal class Travel(start: Int, private val count: Int) {
    private val strip = Weight(start.toFloat())
    private val leftFoot = Weight(start.toFloat())
    private val rightFoot = Weight(start.toFloat())

    /** The pages on the strip, in their order. */
    private var stops = List(count) { it }

    /** Fades in where [leaving] fades out, from 0 to 1. */
    private var arriving: Int? = null
    private var leaving: Int? = null
    private var fade by mutableFloatStateOf(1f)

    private var held = false
    private var heldFrom = 0
    private var running: Job? = null

    /** Nothing moves by itself, for a person who turned that off: the page and the bump are there at once. */
    var calm = false

    /** The page the person is on, or on the way to. */
    var current by mutableIntStateOf(start)
        private set

    /** The pages that can be seen now. */
    var shown by mutableStateOf(setOf(start))
        private set

    /** Where the feet of the bump are, in pages. */
    val left: Float get() = min(leftFoot.at, rightFoot.at)
    val right: Float get() = maxOf(leftFoot.at, rightFoot.at)

    /** Where the pages are: 0.5 is halfway from the first to the second. */
    val position: Float
        get() {
            val before = floor(strip.at).toInt().coerceIn(0, stops.lastIndex)
            val after = (before + 1).coerceAtMost(stops.lastIndex)
            val past = strip.at - before
            // Beyond the ends there is no page to go to, but the way goes on.
            return if (after == before || past < 0) stops[before] + past else stops[before] + (stops[after] - stops[before]) * past
        }

    /** How far [page] is from the middle of the screen, in pages. */
    fun offset(page: Int): Float = stops.indexOf(if (page == leaving) arriving else page).let { if (it < 0) 1f else it - strip.at }

    /** How much of [page] shows: it fades by [far] for every page it is away, and while another takes its place. */
    fun alpha(page: Int, far: Float): Float {
        val near = (1 - abs(offset(page)) * far).coerceIn(0f, 1f)
        return near * when (page) {
            arriving -> fade
            leaving -> 1 - fade
            else -> 1f
        }
    }

    fun go(page: Int, scope: CoroutineScope) {
        if (page == current && !held) return
        held = false
        current = page
        if (calm) return rest()
        makeWay(page)
        play(scope)
    }

    /** Puts [page] on the strip next to what can be seen now. */
    private fun makeWay(page: Int) {
        val before = floor(strip.at).toInt().coerceIn(0, stops.lastIndex)
        val past = strip.at - before
        var low = stops[before]
        var high = if (past > 0) stops[(before + 1).coerceAtMost(stops.lastIndex)] else low
        if (page > low && page < high) {
            // Two pages that are not neighbours are in sight, and this one belongs between them:
            // it comes up in place of the one that shows less.
            if (past < 0.5f) replace(high, page).also { high = page } else replace(low, page).also { low = page }
        }
        val gap = if (page > high) high + 1 until page else page + 1 until low
        stops = (0 until low).filter { it !in gap } + listOf(low, high).distinct() + (high + 1 until count).filter { it !in gap }
        strip.at = stops.indexOf(low) + past
        see(listOf(low, high, page))
    }

    private fun replace(old: Int, new: Int) {
        leaving = old
        arriving = new
        fade = 0f
        see(listOf(old, new))
    }

    private fun see(pages: List<Int>) {
        shown = (pages + listOfNotNull(leaving)).toSet()
    }

    /** A finger took hold of the pages. */
    fun hold(scope: CoroutineScope) {
        held = true
        heldFrom = strip.at.roundToInt().coerceIn(0, stops.lastIndex)
        strip.speed = 0f
        see(listOf(heldFrom - 1, heldFrom, heldFrom + 1).mapNotNull(stops::getOrNull))
        play(scope)
    }

    /** The finger went on by [pages]. */
    fun drag(pages: Float) {
        val beyond = strip.at < 0 || strip.at > stops.lastIndex
        strip.at += if (beyond) pages * BEYOND else pages
    }

    /** The finger let go at [speed], in pages a second, which the pages keep. True when that leads to another page. */
    fun letGo(speed: Float): Boolean {
        if (!held) return false
        held = false
        strip.speed = speed
        val aim = (strip.at + speed * CARRY_S).roundToInt().coerceIn(heldFrom - 1, heldFrom + 1).coerceIn(0, stops.lastIndex)
        val changed = stops[aim] != current
        current = stops[aim]
        if (calm) rest()
        return changed
    }

    private fun play(scope: CoroutineScope) {
        if (running?.isActive == true) return
        running = scope.launch {
            // Android's own setting for how long motion takes. Without any only a finger moves things, and that takes its time.
            val scale = coroutineContext[MotionDurationScale]?.scaleFactor?.takeIf { it > 0 } ?: 1f
            var last = withFrameNanos { it }
            do {
                val more = withFrameNanos { now ->
                    val seconds = ((now - last) / 1e9f / scale).coerceIn(0f, FRAME_S)
                    last = now
                    move(seconds)
                }
            } while (more)
        }
    }

    /** Moves everything on by [seconds]. False once it all stands still where it belongs. */
    internal fun move(seconds: Float): Boolean {
        var left = seconds
        while (left > 0) {
            val step = min(left, STEP_S)
            if (!held) strip.pull(PAGES, stops.indexOf(current).toFloat(), step)
            val aim = if (held) position else current.toFloat()
            val onward = aim > (leftFoot.at + rightFoot.at) / 2
            rightFoot.pull(if (onward) FRONT else REAR, aim, step)
            leftFoot.pull(if (onward) REAR else FRONT, aim, step)
            left -= step
        }
        if (calm) listOf(leftFoot, rightFoot).forEach { it.rest(position) }
        fade = (fade + seconds / FADE_S).coerceAtMost(1f)
        if (fade == 1f && leaving != null) {
            see(shown.filter { it != leaving })
            leaving = null
            arriving = null
        }
        val still = !held && leaving == null && strip.isAt(stops.indexOf(current).toFloat()) &&
            leftFoot.isAt(current.toFloat()) && rightFoot.isAt(current.toFloat())
        if (still) rest()
        return !still
    }

    private fun rest() {
        leaving = null
        arriving = null
        stops = List(count) { it }
        listOf(strip, leftFoot, rightFoot).forEach { it.rest(current.toFloat()) }
        shown = setOf(current)
    }
}
