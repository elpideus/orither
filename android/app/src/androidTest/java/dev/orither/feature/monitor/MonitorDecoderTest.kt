package dev.orither.feature.monitor

import android.graphics.SurfaceTexture
import android.view.Surface
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.InputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** What the decoder throws would end the app: it runs on a thread of its own. */
@RunWith(AndroidJUnit4::class)
class MonitorDecoderTest {
    private val sizes = ArrayList<Pair<Int, Int>>()
    private val texture = SurfaceTexture(0)

    private fun decoder(surface: Surface, stream: InputStream) = MonitorDecoder(surface, stream) { width, height -> sizes += width to height }

    /** The start of a stream: the codec's id, and a picture's size. */
    private fun begun(width: Int, height: Int) = ByteArrayOutputStream().also {
        DataOutputStream(it).run {
            writeInt(0x68323634)
            writeInt(0x80000000.toInt())
            writeInt(width)
            writeInt(height)
        }
    }.toByteArray()

    @Test
    fun aScreenThatIsGoneEndsIt() {
        val surface = Surface(texture).apply { release() }
        assertFalse(decoder(surface, begun(1280, 800).inputStream()).run())
        assertEquals(emptyList<Pair<Int, Int>>(), sizes)
    }

    @Test
    fun aPictureNobodyCanDecodeEndsIt() {
        assertFalse(decoder(Surface(texture), begun(0, 0).inputStream()).run())
    }

    @Test
    fun theEndOfTheStreamIsNoFailure() {
        assertTrue(decoder(Surface(texture), begun(1280, 800).inputStream()).run())
        assertEquals(listOf(1280 to 800), sizes)
    }
}
