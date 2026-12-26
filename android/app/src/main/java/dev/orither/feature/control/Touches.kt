package dev.orither.feature.control

import android.accessibilityservice.AccessibilityService.GestureResultCallback
import android.accessibilityservice.GestureDescription
import android.accessibilityservice.GestureDescription.StrokeDescription
import android.graphics.Path
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.view.MotionEvent
import android.view.ViewConfiguration

/** How long one piece of a gesture lasts: what a finger trails behind the mouse at the least. */
private const val PIECE_MS = 8L

/** Android always answers for a gesture, except when it ends the service meanwhile. */
private const val ANSWER_WITHIN_MS = 2_000L

/** The wheel rests when no notch came for this long. */
private const val WHEEL_RESTS_AFTER_MS = 120L

/** Makes a computer's touches on the phone's screen, by [ControlService]. */
internal class Touches(private val service: () -> ControlService?, private val screen: () -> Place) {
    private val thread = HandlerThread("touches").apply { start() }
    private val handler = Handler(thread.looper)
    private val fingers = Fingers()

    /** The stroke Android knows each finger on the screen by, for the next one to continue. */
    private val strokes = HashMap<Int, StrokeDescription>()
    private var busy = false
    private var closing = false
    private var wheel: Wheel? = null
    private val rested = Runnable {
        wheel?.rested()
        dispatch()
    }
    private val unanswered = Runnable { dropped() }

    fun touch(action: Int, pointer: Long, at: Place) = post {
        when (action) {
            MotionEvent.ACTION_DOWN -> {
                rested.run()
                fingers.down(pointer, at)
            }
            MotionEvent.ACTION_MOVE -> fingers.move(pointer, at)
            MotionEvent.ACTION_UP -> {
                fingers.move(pointer, at)
                fingers.up(pointer)
            }
            MotionEvent.ACTION_CANCEL -> fingers.up(pointer)
        }
    }

    fun scroll(at: Place, horizontal: Float, vertical: Float) = post {
        val wheel = wheel ?: service()?.let(::wheelFor)?.also { wheel = it } ?: return@post
        handler.removeCallbacks(rested)
        wheel.turn(at, horizontal, vertical)
        handler.postDelayed(rested, WHEEL_RESTS_AFTER_MS)
    }

    private fun wheelFor(service: ControlService): Wheel {
        val touch = ViewConfiguration.get(service)
        return Wheel(fingers, touch.scaledVerticalScrollFactor, touch.scaledTouchSlop, { screen().x }, { screen().y })
    }

    /** Lets go of the screen, whatever the computer last said. */
    fun release() = post {
        handler.removeCallbacks(rested)
        fingers.releaseAll()
    }

    /** Lets go, and ends once Android has taken that: a piece that is still on its way comes before it. */
    fun close() {
        release()
        post { closing = true }
    }

    private fun post(work: () -> Unit) {
        handler.post {
            if (closing) return@post
            work()
            dispatch()
        }
    }

    private fun dispatch() {
        if (busy) return
        val pieces = fingers.next()
        if (pieces.isEmpty()) {
            if (closing) thread.quitSafely()
            return
        }
        val service = service() ?: return dropped()
        val goesOn = pieces.any { !it.starts }
        val gesture = GestureDescription.Builder()
        for (piece in pieces) {
            val path = Path().apply {
                moveTo(piece.from.x.toFloat(), piece.from.y.toFloat())
                if (piece.to != piece.from) lineTo(piece.to.x.toFloat(), piece.to.y.toFloat())
            }
            val before = strokes.remove(piece.finger)
            // Android goes on with a gesture only if it starts with exactly the fingers that are on the
            // screen, so one more touches it a moment later.
            val start = if (piece.starts && goesOn) 1L else 0L
            val stroke = before?.continueStroke(path, start, PIECE_MS, !piece.ends) ?: StrokeDescription(path, start, PIECE_MS, !piece.ends)
            if (!piece.ends) strokes[piece.finger] = stroke
            gesture.addStroke(stroke)
        }
        busy = true
        handler.postDelayed(unanswered, ANSWER_WITHIN_MS)
        val taken = runCatching { service.dispatchGesture(gesture.build(), answers, handler) }
            .onFailure { Log.w("Orither", "a touch was refused: $it") }
            .getOrDefault(false)
        if (!taken) dropped()
    }

    private val answers = object : GestureResultCallback() {
        override fun onCompleted(gesture: GestureDescription) {
            handler.removeCallbacks(unanswered)
            busy = false
            wheel?.carryOn()
            dispatch()
        }

        override fun onCancelled(gesture: GestureDescription) = dropped()
    }

    /** A real finger on the screen goes before a computer's, and the next touch starts afresh. */
    private fun dropped() {
        handler.removeCallbacks(unanswered)
        busy = false
        strokes.clear()
        fingers.dropped()
        dispatch()
    }
}
