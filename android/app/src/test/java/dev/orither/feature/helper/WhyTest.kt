package dev.orither.feature.helper

import dev.orither.engine.Debugging
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class WhyTest {
    private val running = Debugging(
        boot = 1_765_000_000_000,
        adbd = "549:998",
        tcpPort = "",
        tlsServer = "",
        usbConfig = "mtp,adb",
        usb = "1",
        wireless = "0",
        developer = "1",
        timeout = "",
        keys = listOf("0123456789abcdef"),
        cgroup = "0::/system/uid_0/pid_549",
    )

    @Test
    fun theSwitchesSayWhatThePersonTurnedOff() {
        assertEquals(Why.DEVELOPER_OPTIONS, Why.at(running, usb = "0", developer = "0"))
        assertEquals(Why.USB_DEBUGGING, Why.at(running, usb = "0", developer = "1"))
        assertEquals(Why.RESTARTED, Why.at(running, usb = "1", developer = "1"))
    }

    @Test
    fun aPhoneThatNeverSetTheSwitchesIsNotReadAsTurnedOff() {
        // Emulators and some phones leave development_settings_enabled unset all along.
        val unset = running.copy(developer = "")
        assertEquals(Why.RESTARTED, Why.at(unset, usb = "1", developer = ""))
        assertEquals(Why.DEVELOPER_OPTIONS, Why.at(unset, usb = "0", developer = "0"))
    }

    @Test
    fun theNextEngineTellsWhatRestartedAdbd() {
        val restarted = running.copy(adbd = "8120:51234")
        assertEquals(Why.TO_NETWORK, Why.after(Why.RESTARTED, running, restarted.copy(tcpPort = "5555")))
        assertEquals(Why.TO_USB, Why.after(Why.RESTARTED, running.copy(tcpPort = "5555"), restarted))
        assertEquals(Why.USB_MODE, Why.after(Why.RESTARTED, running, restarted.copy(usbConfig = "ptp,adb")))
        assertEquals(Why.RESTARTED, Why.after(Why.RESTARTED, running, restarted))
    }

    @Test
    fun anEngineThatDiedUnderTheSameAdbdStoppedByItself() {
        assertEquals(Why.STOPPED, Why.after(Why.RESTARTED, running, running.copy(wireless = "1")))
    }

    @Test
    fun whatThePersonTurnedOffStaysTheAnswer() {
        val restarted = running.copy(adbd = "8120:51234", tcpPort = "5555")
        assertEquals(Why.USB_DEBUGGING, Why.after(Why.USB_DEBUGGING, running, restarted))
        assertEquals(Why.DEVELOPER_OPTIONS, Why.after(Why.DEVELOPER_OPTIONS, running, restarted))
    }

    @Test
    fun aNewBootIsNoDeath() {
        assertTrue(Why.sameBoot(running, running.copy(boot = running.boot + 900)))
        assertFalse(Why.sameBoot(running, running.copy(boot = running.boot + 3_600_000)))
    }
}
