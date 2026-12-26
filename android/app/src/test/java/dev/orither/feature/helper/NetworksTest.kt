package dev.orither.feature.helper

import java.net.InetAddress
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

class NetworksTest {
    private val v4 = InetAddress.getByName("192.168.1.1")
    private val v6 = InetAddress.getByName("fe80::1")
    private val others = listOf("wlan0", "192.168.1.1")

    @Test
    fun aNetworkKeepsItsNameWhenItsSecondGatewayArrives() {
        assertEquals(named(steady(listOf(v4)), others), named(steady(listOf(v4, v6)), others))
        assertNotEquals(named(steady(listOf(v4)), others), named(steady(listOf(InetAddress.getByName("10.0.0.1"))), others))
        // One without IPv4 goes by what it has.
        assertNotEquals(named(steady(listOf(v6)), listOf("wlan0")), named(steady(emptyList()), listOf("wlan0")))
    }

    @Test
    fun onceAllowedAgainThePersonHearsOfItsEndAgain() {
        val known = NetworkMemory(Disk())
        known.told("home")
        known.learn("home", false)
        assertFalse(known.untold("home"))
        known.learn("home", true)
        assertTrue(known.untold("home"))
    }
}
