package dev.orither.feature.helper

import com.flyfishxu.kadb.cert.KadbCert
import com.flyfishxu.kadb.cert.OkioFilePrivateKeyStore
import com.flyfishxu.kadb.exception.AdbPairAuthException
import java.io.IOException
import java.nio.file.Files
import javax.net.ssl.SSLException
import javax.net.ssl.SSLProtocolException
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import okio.Path.Companion.toOkioPath

class OwnAdbTest {
    @Test
    fun aCodeIsItsSixDigitsWhateverIsTypedAroundThem() {
        assertEquals("123456", OwnAdb.pairingCode("123456"))
        assertEquals("123456", OwnAdb.pairingCode(" 123 456 "))
        assertEquals("123456", OwnAdb.pairingCode("code: 123-456"))
        // Keyboards for other scripts type their own digits.
        assertEquals("123456", OwnAdb.pairingCode("١٢٣٤٥٦"))
    }

    @Test
    fun aCodeOfAnyOtherLengthIsNone() {
        assertNull(OwnAdb.pairingCode(""))
        assertNull(OwnAdb.pairingCode("12345"))
        assertNull(OwnAdb.pairingCode("1234567"))
        assertNull(OwnAdb.pairingCode("pairing"))
    }

    @Test
    fun onlyWhatPassesByItselfIsTriedAgainSoon() {
        assertEquals(Started.NOT_YET, OwnAdb.startedAfter("wifi"))
        assertEquals(Started.NOT_YET, OwnAdb.startedAfter("unreachable"))
        assertEquals(Started.NOT_YET, OwnAdb.startedAfter("busy"))
        // These wait for the person.
        assertEquals(Started.NO, OwnAdb.startedAfter("developer"))
        assertEquals(Started.NO, OwnAdb.startedAfter("unfamiliar"))
        assertEquals(Started.NO, OwnAdb.startedAfter("denied"))
        assertEquals(Started.NO, OwnAdb.startedAfter("permission"))
    }

    @Test
    fun aKeyTheTlsAlertTurnsAwayIsRefused() {
        // As Android 16 reports it once Wireless debugging has forgotten the key: on the first read, after the handshake.
        val alert = SSLProtocolException(
            "Read error: ssl=0x7360: Failure in SSL library, usually a protocol error\n" +
                "error:10000416:SSL routines:OPENSSL_internal:SSLV3_ALERT_CERTIFICATE_UNKNOWN (external/boringssl/src/ssl/tls_record.cc:484)",
        )
        assertTrue(OwnAdb.refused(alert))
        assertTrue(OwnAdb.refused(IOException("TLS handshake failed", alert)))
        assertTrue(OwnAdb.refused(AdbPairAuthException()))
    }

    @Test
    fun otherFailuresAreNotARefusal() {
        assertFalse(OwnAdb.refused(IOException("Connection refused")))
        assertFalse(OwnAdb.refused(SSLException("Read timed out")))
    }

    @Test
    fun theKeyPairIsMadeOnceAndKeptInItsFile() {
        val file = Files.createTempDirectory("own-adb").resolve("adb/key.pem").toFile()
        KadbCert.configure(OkioFilePrivateKeyStore(file.toOkioPath()))
        val made = KadbCert.ensureReady()
        assertTrue(file.isFile)
        // As after the app starts again: the same key comes back from the file.
        KadbCert.configure(OkioFilePrivateKeyStore(file.toOkioPath()))
        assertContentEquals(made.privateKeyPem, KadbCert.ensureReady().privateKeyPem)
        file.parentFile?.parentFile?.deleteRecursively()
    }
}
