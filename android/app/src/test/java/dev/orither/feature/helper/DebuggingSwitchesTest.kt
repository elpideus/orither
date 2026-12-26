package dev.orither.feature.helper

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class DebuggingSwitchesTest {
    @Test
    fun offIsOffWhereThePhoneSaysSo() {
        assertEquals("0", DebuggingSwitches.known("0", sdk = 36, changed = false))
        assertEquals("1", DebuggingSwitches.known("1", sdk = 36, changed = false))
    }

    @Test
    fun android17SaysOffWhateverItIsSoOnlyAChangeCounts() {
        assertEquals("", DebuggingSwitches.known("0", sdk = 37, changed = false))
        assertEquals("0", DebuggingSwitches.known("0", sdk = 37, changed = true))
        // A version that still tells the truth is believed.
        assertEquals("1", DebuggingSwitches.known("1", sdk = 37, changed = true))
    }

    @Test
    fun android17SaysThatWirelessDebuggingIsOffUntilItChanges() {
        var said = false
        val switch = HiddenSwitch { said }
        assertFalse(switch.isOn || switch.isCertain)
        // The engine saw it, or Orither turned it on. Nothing tells of that before it changes.
        switch.known = true
        assertTrue(switch.isOn && switch.isCertain)
        said = true
        switch.changed()
        assertTrue(switch.isOn)
        // Now it tells the truth, also of what others do.
        said = false
        assertFalse(switch.isOn)
        assertTrue(switch.isCertain)
    }
}
