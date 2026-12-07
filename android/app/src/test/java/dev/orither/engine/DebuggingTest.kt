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
}
