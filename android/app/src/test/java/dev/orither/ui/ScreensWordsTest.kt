package dev.orither.ui

import dev.orither.R
import dev.orither.feature.input.RemoteInput
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ScreensWordsTest {
    @Test
    fun whatATapDoesIsSaidOnce() {
        // What the computer says ends with it, and the phone adds it to everything.
        assertEquals("Your computer did not allow it.", withoutTap("Your computer did not allow it. Tap to ask again."))
        assertEquals("Control was stopped on your computer.", withoutTap("Control was stopped on your computer. Tap to start it again."))
        assertEquals("Your computer could not start remote control.", withoutTap("Your computer could not start remote control. Tap to try again."))
        assertEquals("Your computer stopped sharing its screens.", withoutTap("Your computer stopped sharing its screens."))
    }

    @Test
    fun aTapIsOfferedOnlyWhereItHelps() {
        assertTrue(tapHelps("Your computer could not start remote control. Tap to try again."))
        assertTrue(tapHelps("the other device did not answer"))
        assertFalse(tapHelps("This computer's desktop does not let other devices control it."))
        assertFalse(tapHelps("On X11, KDE does not let other devices control this computer. Choose the Wayland session when you log in to it."))
    }

    @Test
    fun aKeyIsCalledWhatTheComputersKeyboardSays() {
        assertEquals(R.string.key_windows, modifiers(onWindows = true).toMap()[RemoteInput.META])
        assertEquals(R.string.key_super, modifiers(onWindows = false).toMap()[RemoteInput.META])
    }
}
