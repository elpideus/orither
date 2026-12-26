package dev.orither.feature.update

import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class AfterUpdateTest {
    @Test
    fun aWindowWasOpenWhereTheEndedAppNotedIt() {
        assertTrue(AfterUpdate.wasOpen(byteArrayOf(1)))
        assertFalse(AfterUpdate.wasOpen(byteArrayOf(0)))
        assertFalse(AfterUpdate.wasOpen(ByteArray(0)))
        assertFalse(AfterUpdate.wasOpen(null))
    }

    @Test
    fun aWindowComesBackOnlyToSomebodyWhoIsStillThere() {
        assertTrue(AfterUpdate.mayReturn(2_000, unlocked = true))
        assertFalse(AfterUpdate.mayReturn(2_000, unlocked = false))
        assertFalse(AfterUpdate.mayReturn(60_000, unlocked = true))
        // The phone's clock was set back meanwhile.
        assertFalse(AfterUpdate.mayReturn(-5_000, unlocked = true))
    }
}
