package dev.orither.engine

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class DebuggingTest {
    @Test
    fun readsTheStartTimeAfterANameWithSpaces() {
        val stat = "549 (adb d) S 1 549 0 0 -1 4194624 2093 0 0 0 9 7 0 0 20 0 6 0 998 2232745984 1532 18446744073709551615"
        assertEquals("998", Debugging.startTime(stat))
    }

    @Test
    fun findsTheKeysAdbdKeeps() {
        // As the Android 16 emulator prints it, with its binary keystore after the keys.
        val dump = """
            ADB MANAGER STATE (dumpsys adb):
            {
              debugging_manager={
                connected_to_adb=true
                user_keys=QAAAABX7vjnD first@host
            QAAAAC9second second@host

                keystore=ABX 2 keyStore version adbKey key QAAAABX7vjnD
              }
            }
        """.trimIndent()
        assertEquals(listOf(Debugging.fingerprint("QAAAABX7vjnD"), Debugging.fingerprint("QAAAAC9second")), Debugging.keys(dump))
    }

    @Test
    fun noKeysAfterTheyWereRevoked() {
        val dump = "{\n  debugging_manager={\n    connected_to_adb=false\n    user_keys=\n    keystore=\n  }\n}"
        assertTrue(Debugging.keys(dump).isEmpty())
        assertTrue(Debugging.keys("Can't find service: adb").isEmpty())
    }

    @Test
    fun aFingerprintIsShortAndStable() {
        // The computer names its own key the same way: the first 8 bytes of SHA-256 over the base64 text.
        assertEquals("e3b0c44298fc1c14", Debugging.fingerprint(""))
        assertEquals(16, Debugging.fingerprint("QAAAABX7vjnD").length)
    }

    @Test
    fun knowsWhereWirelessDebuggingIsAllowedForGood() {
        val status = """
            Wifi is connected to "AndroidWifi"
            WifiInfo: SSID: "AndroidWifi", BSSID: 02:15:B2:00:00:01, MAC: 02:15:b2:00:00:00, IP: /10.0.2.16
        """.trimIndent()
        val here = Debugging.accessPoint(status)
        assertEquals("02:15:b2:00:00:01", here)
        // A name that looks like an address is not one, and off Wi-Fi there is none.
        assertEquals(null, Debugging.accessPoint("Wifi is enabled\nWifi is not connected"))
        val dump = "user_keys=QAAAABX7vjnD 02:15:b2:00:00:01\n keystore=ABX 2 keyStore wifiAP bssid %s\n}"
        val name = Debugging.networkName(status)
        assertEquals("\"AndroidWifi\"", name)
        assertEquals(true, Debugging.allows(dump.format("02:15:b2:00:00:01"), here!!, name))
        assertEquals(false, Debugging.allows(dump.format("02:15:b2:00:00:02"), here, name))
        // A phone that does not say is not one that says no.
        assertEquals(null, Debugging.allows("Can't find service: adb", here, name))
        assertEquals(null, Debugging.allows("{\n  debugging_manager={\n    connected_to_adb=true\n    user_keys=\n  }\n}", here, name))
        assertEquals(null, Debugging.accessPoint("WifiInfo: SSID: <unknown ssid>, BSSID: 02:00:00:00:00:00"))
    }

    /** As the Android 17 emulator prints it. */
    @Test
    fun whatWirelessDebuggingIsOpenOnIsNotAllowedForGood() {
        fun dump(keystore: String?, open: String, trusted: Boolean) = """
            ADB MANAGER STATE (dumpsys adb):
            {
              debugging_manager={
                connected_to_adb=true
                user_keys=QAAAABX7vjnD home@host
                ${keystore?.let { "keystore=ABX 2 keyStore version adbKey key QAAAABX7vjnD home@host $it" }.orEmpty()}
                adb_wifi={
                  enabled=${open.isNotEmpty()}
                  network_bssid=$open
                  network_ssid=${if (open.isEmpty()) "" else "\"home\""}
                  is_trusted_network=$trusted
                  tls_port=${if (open.isEmpty()) 0 else 41771}
                }
              }
            }
        """.trimIndent()
        val here = "02:15:b2:00:00:01"
        val name = "\"home\""
        // Allowed without the tick: it is open here, and the next start of the phone ends that.
        assertEquals(false, Debugging.allows(dump(keystore = "", open = here, trusted = false), here, name))
        assertEquals(false, Debugging.allows(dump(keystore = null, open = here, trusted = false), here, name))
        assertEquals(false, Debugging.allows(dump(keystore = null, open = "", trusted = false), here, name))
        assertEquals(false, Debugging.allows(dump("wifiAP bssid 02:15:b2:00:00:07 ssid \"home 2\"", open = here, trusted = false), here, name))
        val kept = "wifiAP bssid 02:15:B2:00:00:01 ssid \"home\""
        assertEquals(true, Debugging.allows(dump(kept, open = here, trusted = true), here, name))
        // Android says that it trusts no network while Wireless debugging is off.
        assertEquals(true, Debugging.allows(dump(kept, open = "", trusted = false), here, name))
        // Another access point of the same Wi-Fi. Android goes on with the one it opened on.
        assertEquals(true, Debugging.allows(dump(kept, open = here, trusted = true), "02:15:b2:00:00:09", name))
        // One that Android 16 kept has no name.
        assertEquals(true, Debugging.allows(dump("wifiAP bssid $here ssid", open = "", trusted = false), here, name))
        assertEquals(false, Debugging.allows(dump("wifiAP bssid $here ssid", open = "", trusted = false), "02:15:b2:00:00:09", name))
    }
}
