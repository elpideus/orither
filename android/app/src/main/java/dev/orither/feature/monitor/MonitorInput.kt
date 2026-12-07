package dev.orither.feature.monitor

import android.view.MotionEvent
import java.io.OutputStream
import java.util.concurrent.Executors
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Touch, pen and mouse on the monitor, as the computer's 16-byte records
 * (`orither_monitor::record`, which documents the layout): kind, slot, tool, buttons,
 * x and y as fractions of the monitor, pressure, tilt, and scroll or a button.
 * Records go out on a thread of their own, so a slow link never stalls the UI.
 */
class MonitorInput(private val out: OutputStream) {
    private val writer = Executors.newSingleThreadExecutor { Thread(it, "monitor input").apply { isDaemon = true } }

    /** Sends a touch screen or stylus event on a view of [width] by [height] pixels. */
    fun touch(event: MotionEvent, width: Int, height: Int) {
        val records = ArrayList<ByteArray>()
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN ->
                records += record(KIND_DOWN, event, event.actionIndex, width, height)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP ->
                records += record(KIND_UP, event, event.actionIndex, width, height)
            MotionEvent.ACTION_CANCEL ->
                for (i in 0 until event.pointerCount) records += record(KIND_CANCEL, event, i, width, height)
            MotionEvent.ACTION_MOVE -> {
                // A pen draws between frames: every sample counts, the batched ones too.
                for (h in 0 until event.historySize) {
                    for (i in 0 until event.pointerCount) records += record(KIND_MOVE, event, i, width, height, h)
                }
                for (i in 0 until event.pointerCount) records += record(KIND_MOVE, event, i, width, height)
            }
        }
        send(records)
    }

    /** Hover, mouse buttons and the wheel, from `onGenericMotionEvent`. Returns whether it was one. */
    fun generic(event: MotionEvent, width: Int, height: Int): Boolean {
        val records = when (event.actionMasked) {
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE ->
                listOf(record(KIND_HOVER, event, 0, width, height))
            MotionEvent.ACTION_SCROLL -> listOf(
                record(KIND_SCROLL, event, 0, width, height,
                    a = (event.getAxisValue(MotionEvent.AXIS_HSCROLL) * 120).roundToInt(),
                    b = (-event.getAxisValue(MotionEvent.AXIS_VSCROLL) * 120).roundToInt()),
            )
            else -> return false
        }
        send(records)
        return true
    }

    private fun send(records: List<ByteArray>) {
        if (records.isEmpty()) return
        val bytes = ByteArray(records.size * SIZE)
        records.forEachIndexed { i, record -> record.copyInto(bytes, i * SIZE) }
        writer.execute { runCatching { out.write(bytes); out.flush() } }
    }

    fun close() {
        writer.shutdown()
        runCatching { out.close() }
    }

    companion object {
        const val SIZE = 16
        const val KIND_DOWN = 1
        const val KIND_MOVE = 2
        const val KIND_UP = 3
        const val KIND_CANCEL = 4
        const val KIND_HOVER = 5
        const val KIND_SCROLL = 7
        private const val TOOL_FINGER = 0
        private const val TOOL_STYLUS = 1
        private const val TOOL_ERASER = 2
        private const val TOOL_MOUSE = 3

        /** One record. [history] picks a batched sample; -1 is the current one. */
        fun record(
            kind: Int, event: MotionEvent, index: Int, width: Int, height: Int,
            history: Int = -1, a: Int = 0, b: Int = 0,
        ): ByteArray {
            fun axis(axis: Int) =
                if (history < 0) event.getAxisValue(axis, index) else event.getHistoricalAxisValue(axis, index, history)
            val x = if (history < 0) event.getX(index) else event.getHistoricalX(index, history)
            val y = if (history < 0) event.getY(index) else event.getHistoricalY(index, history)
            val tool = when (event.getToolType(index)) {
                MotionEvent.TOOL_TYPE_STYLUS -> TOOL_STYLUS
                MotionEvent.TOOL_TYPE_ERASER -> TOOL_ERASER
                MotionEvent.TOOL_TYPE_MOUSE -> TOOL_MOUSE
                else -> TOOL_FINGER
            }
            // Tilt is an angle from upright, orientation its direction: split along x and y.
            val tilt = Math.toDegrees(axis(MotionEvent.AXIS_TILT).toDouble())
            val towards = axis(MotionEvent.AXIS_ORIENTATION).toDouble()
            return encode(
                kind = kind,
                slot = event.getPointerId(index),
                tool = tool,
                buttons = buttons(event.buttonState),
                x = x / width.coerceAtLeast(1),
                y = y / height.coerceAtLeast(1),
                pressure = if (tool == TOOL_FINGER) 0f else axis(MotionEvent.AXIS_PRESSURE),
                tiltX = (tilt * sin(towards)).roundToInt(),
                tiltY = (-tilt * cos(towards)).roundToInt(),
                a = a,
                b = b,
            )
        }

        private fun buttons(state: Int): Int {
            var buttons = 0
            if (state and MotionEvent.BUTTON_PRIMARY != 0) buttons = buttons or 1
            if (state and MotionEvent.BUTTON_SECONDARY != 0) buttons = buttons or 2
            if (state and MotionEvent.BUTTON_TERTIARY != 0) buttons = buttons or 4
            if (state and MotionEvent.BUTTON_STYLUS_PRIMARY != 0) buttons = buttons or 8
            if (state and MotionEvent.BUTTON_STYLUS_SECONDARY != 0) buttons = buttons or 16
            return buttons
        }

        /** The record's bytes. A test checks them against the computer's. */
        fun encode(
            kind: Int, slot: Int, tool: Int, buttons: Int, x: Float, y: Float,
            pressure: Float, tiltX: Int, tiltY: Int, a: Int, b: Int,
        ): ByteArray {
            fun unit(value: Float) = (value.coerceIn(0f, 1f) * 65535f).roundToInt()
            val bytes = ByteArray(SIZE)
            bytes[0] = kind.toByte()
            bytes[1] = slot.coerceIn(0, 255).toByte()
            bytes[2] = tool.toByte()
            bytes[3] = buttons.toByte()
            for ((at, value) in listOf(4 to unit(x), 6 to unit(y), 8 to unit(pressure), 12 to a, 14 to b)) {
                bytes[at] = (value shr 8).toByte()
                bytes[at + 1] = value.toByte()
            }
            bytes[10] = tiltX.coerceIn(-90, 90).toByte()
            bytes[11] = tiltY.coerceIn(-90, 90).toByte()
            return bytes
        }
    }
}
