package dev.orither.feature.capture

import dev.orither.feature.access.What
import dev.orither.feature.control.letsGo
import dev.orither.feature.control.uses
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class MessagesTest {
    private fun hex(text: String) = text.replace(" ", "").chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    /** As `orither_viewer::control` writes them. */
    private val touch = hex("02 00 ffffffffffffffff 00000064 000000c8 0438 0924 ffff 00000001 00000001")
    private val scroll = hex("03 00000064 000000c8 0438 0924 0000 07ff 00000000")
    private val key = hex("00 01 00000043 00000000 00001000")
    private val text = hex("01 00000003") + "hé".toByteArray()

    @Test
    fun theWindowsMessagesAreReadInTurn() {
        val sent = touch + scroll + key + text + hex("04 00") + hex("0a 00") + hex("10 01 61") + hex("11") +
            hex("15 0320 0258") + hex("64 000f4240")
        val reader = MessageReader(ByteArrayInputStream(sent))
        val at = Spot(100, 200, 1080, 2340)
        assertEquals(Message.Touch(0, -1, at), reader.next()?.message)
        val turned = reader.next()?.message as Message.Scroll
        assertEquals(at, turned.at)
        assertEquals(1f, turned.vertical, 0.01f)
        assertEquals(0f, turned.horizontal)
        assertEquals(Message.Key(1, 67, 0, 0x1000), reader.next()?.message)
        assertEquals(Message.Text("hé"), reader.next()?.message)
        assertEquals(Message.Back(0), reader.next()?.message)
        assertEquals(Message.Power(false), reader.next()?.message)
        assertEquals(Message.StartApp("a"), reader.next()?.message)
        assertEquals(Message.ResetVideo, reader.next()?.message)
        assertEquals(Message.Resize(800, 600), reader.next()?.message)
        assertEquals(Message.BitRate(1_000_000), reader.next()?.message)
        assertNull(reader.next())
    }

    @Test
    fun eachKeepsTheBytesItCameAs() {
        val reader = MessageReader(ByteArrayInputStream(touch + text + scroll))
        assertContentEquals(touch, reader.next()?.bytes)
        assertContentEquals(text, reader.next()?.bytes)
        assertContentEquals(scroll, reader.next()?.bytes)
    }

    @Test
    fun whatItDoesNotKnowEndsIt() {
        assertFailsWith<IllegalStateException> { MessageReader(ByteArrayInputStream(hex("63"))).next() }
        assertFailsWith<IllegalArgumentException> { MessageReader(ByteArrayInputStream(hex("01 7fffffff"))).next() }
    }

    @Test
    fun touchAndTypingAreToldApart() {
        val at = Spot(0, 0, 1, 1)
        assertEquals(What.TOUCH, uses(Message.Touch(0, -1, at)))
        assertEquals(What.TOUCH, uses(Message.Scroll(at, 0f, 1f)))
        assertEquals(What.TOUCH, uses(Message.Key(0, 3, 0, 0)))
        assertEquals(What.TYPING, uses(Message.Key(0, 67, 0, 0)))
        assertEquals(What.TYPING, uses(Message.Text("a")))
        assertNull(uses(Message.ResetVideo))
        assertTrue(letsGo(Message.Touch(1, -1, at)))
        assertFalse(letsGo(Message.Touch(0, -1, at)))
        assertFalse(letsGo(Message.Text("a")))
    }

    @Test
    fun videoIsFramedAsScrcpyDoesIt() {
        val out = ByteArrayOutputStream()
        val stream = VideoStream(out)
        stream.open()
        stream.size(1080, 2340)
        stream.packet(ByteBuffer.wrap(byteArrayOf(1, 2)), 0, config = true, key = false)
        stream.packet(ByteBuffer.wrap(byteArrayOf(3)), 1_000_000, config = false, key = true)
        val expected = hex("68323634") + hex("80000000 00000438 00000924") +
            hex("4000000000000000 00000002 0102") + hex("20000000000f4240 00000001 03")
        assertContentEquals(expected, out.toByteArray())
    }

    @Test
    fun picturesKeepTheScreensShape() {
        assertEquals(1080 to 2400, fitted(1080, 2400, 0))
        assertEquals(864 to 1920, fitted(1080, 2400, 1920))
        assertEquals(1920 to 864, fitted(2400, 1080, 1920))
        assertEquals(720 to 1280, fitted(720, 1285, 1920))
    }
}
