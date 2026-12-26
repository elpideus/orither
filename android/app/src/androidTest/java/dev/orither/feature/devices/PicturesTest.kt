package dev.orither.feature.devices

import android.graphics.Bitmap
import android.graphics.Color
import android.media.ExifInterface
import android.net.Uri
import androidx.core.graphics.createBitmap
import androidx.test.platform.app.InstrumentationRegistry
import dev.orither.R
import java.io.File
import java.util.zip.CRC32
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Test

/** What a person may choose as a computer's picture, whatever is in the file. */
class PicturesTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val file = File(context.cacheDir, "chosen")

    @After
    fun away() {
        file.delete()
    }

    private fun open() = runBlocking { openPicture(context.contentResolver, Uri.fromFile(file)) }
    private fun refused() = assertFailsWith<NoPicture> { open() }.words

    /** Red on the left and blue on the right. */
    private fun halves(width: Int, height: Int) = createBitmap(width, height).apply {
        eraseColor(Color.BLUE)
        for (x in 0 until width / 2) for (y in 0 until height) setPixel(x, y, Color.RED)
    }

    private fun write(picture: Bitmap, format: Bitmap.CompressFormat = Bitmap.CompressFormat.PNG) = file.outputStream().use { picture.compress(format, 90, it) }

    @Test
    fun aPictureIsReadNoLargerThanItIsNeeded() {
        write(halves(3200, 800))
        val picture = open()
        assertEquals(1600 to 400, picture.width to picture.height)
        val kept = cropped(picture, 0, 0, 400)
        assertEquals(400 to 400, kept.width to kept.height)
        write(halves(1500, 1500))
        assertEquals(480, cropped(open(), 0, 0, 1500).width)
    }

    @Test
    fun aPictureIsUpright() {
        write(halves(80, 40), Bitmap.CompressFormat.JPEG)
        ExifInterface(file).apply { setAttribute(ExifInterface.TAG_ORIENTATION, "${ExifInterface.ORIENTATION_ROTATE_90}") }.saveAttributes()
        val picture = open()
        assertEquals(40 to 80, picture.width to picture.height)
        // Its left is at the top now.
        assertEquals(true, Color.red(picture.getPixel(20, 10)) > 200)
        assertEquals(true, Color.blue(picture.getPixel(20, 70)) > 200)
    }

    @Test
    fun whatIsNoPictureIsSaidToBeNone() {
        file.writeText("Dear diary, this is a .jpg in name only.")
        assertEquals(R.string.picture_none, refused())
        file.writeBytes(ByteArray(0))
        assertEquals(R.string.picture_none, refused())
    }

    @Test
    fun aPictureThatBreaksOffIsSaidToBeDamaged() {
        write(halves(800, 800), Bitmap.CompressFormat.JPEG)
        file.writeBytes(file.readBytes().let { it.copyOf(it.size / 2) })
        assertEquals(R.string.picture_broken, refused())
    }

    @Test
    fun aPictureThatWouldFillTheMemoryIsNotRead() {
        // A few bytes that say they are 60 000 by 60 000 pixels.
        fun chunk(name: String, data: ByteArray): ByteArray {
            fun number(value: Int) = byteArrayOf((value shr 24).toByte(), (value shr 16).toByte(), (value shr 8).toByte(), value.toByte())
            val body = name.toByteArray() + data
            return number(data.size) + body + number(CRC32().apply { update(body) }.value.toInt())
        }
        val header = byteArrayOf(0, 0, 0xEA.toByte(), 0x60, 0, 0, 0xEA.toByte(), 0x60, 8, 2, 0, 0, 0)
        file.writeBytes(byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A) + chunk("IHDR", header) + chunk("IDAT", ByteArray(64)) + chunk("IEND", ByteArray(0)))
        assertEquals(R.string.picture_too_large, refused())
    }

    @Test
    fun aFileThatIsGoneIsSaidToBe() {
        assertEquals(R.string.picture_gone, refused())
    }
}
