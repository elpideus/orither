package dev.orither.feature.calls

import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class CallMuteTest {
    private val phone = object : CallMute.Microphone {
        override var muted = false
        override var ours = false
    }

    @Test
    fun `the microphone is silent only while a computer speaks`() {
        val mute = CallMute(phone)
        mute.begin()
        assertTrue(phone.muted)
        mute.end()
        assertFalse(phone.muted)
        assertFalse(phone.ours)
    }

    @Test
    fun `a computer that begins before the other has ended leaves nothing muted`() {
        val mute = CallMute(phone)
        mute.begin()
        mute.begin()
        mute.end()
        assertTrue(phone.muted)
        mute.end()
        assertFalse(phone.muted)
    }

    @Test
    fun `one that the person muted stays muted`() {
        phone.muted = true
        val mute = CallMute(phone)
        mute.begin()
        mute.end()
        assertTrue(phone.muted)
    }

    @Test
    fun `an app that ended in a call unmutes at its next start what it had muted`() {
        CallMute(phone).begin()
        CallMute(phone)
        assertFalse(phone.muted)
    }

    @Test
    fun `an app that starts leaves what somebody else muted`() {
        phone.muted = true
        CallMute(phone)
        assertTrue(phone.muted)
    }
}
