package dev.orither.feature.hardware

import dev.orither.R
import dev.orither.feature.access.What
import kotlin.test.Test
import kotlin.test.assertEquals

class HardwareNoticeTest {
    @Test
    fun oneNoticeNamesAllThatAComputerUses() {
        assertEquals(R.string.hardware_screen to null, HardwareNotice.words(setOf(What.SCREEN)))
        assertEquals(R.string.hardware_microphone to null, HardwareNotice.words(setOf(What.MICROPHONE)))
        assertEquals(R.string.hardware_both to null, HardwareNotice.words(HARDWARE))
        assertEquals(R.string.hardware_screen to R.string.hardware_also_microphone, HardwareNotice.words(setOf(What.MICROPHONE, What.SCREEN)))
        assertEquals(R.string.hardware_screen to R.string.hardware_also_both, HardwareNotice.words(NAMED))
    }
}
