package dev.orither.feature.capture

import java.io.DataInputStream
import java.io.EOFException
import java.io.InputStream

/** Where on a picture of the given size something happened. */
internal data class Spot(val x: Int, val y: Int, val width: Int, val height: Int)

/**
 * What a computer's window sends about the phone it shows: scrcpy's control messages, those that
 * `orither_viewer::control` writes. The engine's scrcpy server takes them as they are; without
 * the engine the app follows them itself.
 */
internal sealed interface Message {
    /** A key, by Android's own numbers for the action, the key and the modifiers. */
    data class Key(val action: Int, val code: Int, val repeat: Int, val meta: Int) : Message
    data class Text(val text: String) : Message
    data class Touch(val action: Int, val pointer: Long, val at: Spot) : Message

    /** The wheel, in notches: up and right are positive. */
    data class Scroll(val at: Spot, val horizontal: Float, val vertical: Float) : Message
    data class Back(val action: Int) : Message

    /** The phone's own display on or off, while the computer goes on showing it. */
    data class Power(val on: Boolean) : Message
    data class StartApp(val name: String) : Message

    /** The computer missed pictures and needs a whole one. */
    data object ResetVideo : Message
    data class Resize(val width: Int, val height: Int) : Message
    data class BitRate(val bitsPerSecond: Int) : Message
}

/** A message, and the bytes it came as. */
internal class Received(val message: Message, val bytes: ByteArray)

/** Reads [Message]s from [input] as they come. */
internal class MessageReader(input: InputStream) {
    private val taken = Taken(input)
    private val data = DataInputStream(taken)

    /** The next message, or null once the computer has closed its end. */
    fun next(): Received? {
        taken.clear()
        return try {
            Received(read(data.readUnsignedByte()), taken.bytes())
        } catch (_: EOFException) {
            null
        }
    }

    private fun read(type: Int): Message = when (type) {
        KEY -> Message.Key(data.readUnsignedByte(), data.readInt(), data.readInt(), data.readInt())
        TEXT -> Message.Text(text(data.readInt()))
        TOUCH -> {
            val touch = Message.Touch(data.readUnsignedByte(), data.readLong(), spot())
            // The pressure and the mouse's buttons, which a finger does not have.
            data.readFully(ByteArray(PRESSURE_AND_BUTTONS))
            touch
        }
        SCROLL -> {
            val scroll = Message.Scroll(spot(), notches(), notches())
            data.readInt()
            scroll
        }
        BACK -> Message.Back(data.readUnsignedByte())
        POWER -> Message.Power(data.readUnsignedByte() != 0)
        START_APP -> Message.StartApp(text(data.readUnsignedByte()))
        RESET_VIDEO -> Message.ResetVideo
        RESIZE -> Message.Resize(data.readUnsignedShort(), data.readUnsignedShort())
        BIT_RATE -> Message.BitRate(data.readInt())
        else -> error("a message of the unknown type $type")
    }

    private fun spot() = Spot(data.readInt(), data.readInt(), data.readUnsignedShort(), data.readUnsignedShort())

    private fun notches() = data.readShort() / Short.MAX_VALUE.toFloat() * SCROLL_RANGE

    private fun text(length: Int): String {
        require(length in 0..LONGEST_TEXT) { "a text of $length bytes" }
        return ByteArray(length).also(data::readFully).decodeToString()
    }

    /** Keeps what was read since the last [clear], for passing a message on as it came. */
    private class Taken(private val input: InputStream) : InputStream() {
        private var kept = ByteArray(FIRST_KEPT)
        private var length = 0

        fun clear() {
            length = 0
        }

        fun bytes(): ByteArray = kept.copyOf(length)

        override fun read(): Int = input.read().also { if (it >= 0) keep(1) { at -> kept[at] = it.toByte() } }

        override fun read(buffer: ByteArray, offset: Int, count: Int): Int {
            val read = input.read(buffer, offset, count)
            if (read > 0) keep(read) { at -> buffer.copyInto(kept, at, offset, offset + read) }
            return read
        }

        private inline fun keep(count: Int, copy: (Int) -> Unit) {
            if (length + count > kept.size) kept = kept.copyOf(maxOf(kept.size * 2, length + count))
            copy(length)
            length += count
        }
    }

    private companion object {
        const val KEY = 0
        const val TEXT = 1
        const val TOUCH = 2
        const val SCROLL = 3
        const val BACK = 4
        const val POWER = 10
        const val START_APP = 16
        const val RESET_VIDEO = 17
        const val RESIZE = 21

        /** Orither's own, see android/scrcpy. */
        const val BIT_RATE = 100

        const val PRESSURE_AND_BUTTONS = 10
        const val SCROLL_RANGE = 16f

        /** scrcpy sends no more than 300 bytes of text at once. */
        const val LONGEST_TEXT = 4096
        const val FIRST_KEPT = 64
    }
}
