package dev.orither.feature.monitor

import kotlin.test.Test
import kotlin.test.assertContentEquals

class MonitorInputTest {
    @Test
    fun recordsAreTheComputersBytes() {
        // The same record as orither_monitor::record's test: a stylus moving, side button held.
        val bytes = MonitorInput.encode(
            kind = MonitorInput.KIND_MOVE, slot = 3, tool = 1, buttons = 8, x = 0.25f, y = 0.75f,
            pressure = 0.5f, tiltX = -30, tiltY = 12, a = 0, b = 0,
        )
        val expected = intArrayOf(2, 3, 1, 8, 0x40, 0x00, 0xbf, 0xff, 0x80, 0x00, 0xe2, 12, 0, 0, 0, 0)
        assertContentEquals(expected.map { it.toByte() }.toByteArray(), bytes)
    }

    @Test
    fun scrollIsSignedAndBigEndian() {
        val bytes = MonitorInput.encode(
            kind = MonitorInput.KIND_SCROLL, slot = 0, tool = 3, buttons = 0, x = 0f, y = 0f,
            pressure = 0f, tiltX = 0, tiltY = 0, a = 120, b = -240,
        )
        assertContentEquals(byteArrayOf(0, 120, 0xff.toByte(), 0x10), bytes.copyOfRange(12, 16))
    }
}
