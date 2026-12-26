package dev.orither.feature.files

import java.io.File
import java.security.MessageDigest
import java.time.LocalDate
import java.time.ZoneId
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.coroutines.runBlocking

private const val MEDIA = "Android/media/com.whatsapp/WhatsApp/Media"

class WhatsAppFilesTest {
    private val storage: File = kotlin.io.path.createTempDirectory("whatsapp").toFile()
    private val files = WhatsAppFiles { listOf(storage) }

    @AfterTest
    fun clear() {
        storage.deleteRecursively()
    }

    private fun put(path: String, text: String): File = storage.resolve(path).apply {
        parentFile!!.mkdirs()
        writeText(text)
    }

    private fun find(text: String, kind: String = "image", at: LocalDate = LocalDate.of(2025, 11, 5)): File? {
        val hash = MessageDigest.getInstance("SHA-256").digest(text.toByteArray()).joinToString("") { "%02x".format(it) }
        return runBlocking { files.find(kind, text.length.toLong(), hash, at.atTime(12, 0).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()) }
    }

    @Test
    fun onlyTheSameFileIsFoundAndNotOneOfItsSize() {
        put("$MEDIA/WhatsApp Images/IMG-20251105-WA0001.jpg", "heron one")
        assertNull(find("heron two"))
        val two = put("$MEDIA/WhatsApp Images/IMG-20251105-WA0002.jpg", "heron two")
        assertEquals(two, find("heron two"))
        assertNull(find("heron"))
    }

    @Test
    fun itIsFoundInEveryPlaceWhatsAppKeepsFiles() {
        for ((at, path) in listOf(
            "$MEDIA/WhatsApp Images/Sent/one.jpg",
            "$MEDIA/WhatsApp Images/Private/two.jpg",
            "$MEDIA/WhatsApp Documents/a photo sent as a file.jpg",
            "Android/media/com.whatsapp.w4b/WhatsApp Business/Media/WhatsApp Business Images/three.jpg",
            "WhatsApp/Media/WhatsApp Images/four.jpg",
        ).withIndex()) {
            val file = put(path, "photo number $at")
            assertEquals(file, find("photo number $at"), path)
        }
    }

    @Test
    fun nothingElseOfThePhoneIsLookedAt() {
        put("DCIM/Camera/photo.jpg", "mine")
        put("$MEDIA/.Statuses/status.jpg", "mine")
        put("Android/media/com.whatsapp/WhatsApp/Databases/msgstore.db", "mine")
        assertNull(find("mine"))
    }

    @Test
    fun ofTwoTheOneInTheFolderForItsKindAndNearestItsWeekIsTaken() {
        put("$MEDIA/WhatsApp Audio/copy.opus", "a voice")
        for (week in listOf("202401", "202544", "202546", "202601")) put("$MEDIA/WhatsApp Voice Notes/$week/PTT.opus", "a voice")
        fun week(at: LocalDate) = find("a voice", "voice", at)?.parentFile?.name
        assertEquals("202546", week(LocalDate.of(2025, 11, 12)))
        assertEquals("202601", week(LocalDate.of(2025, 12, 31)))
        assertEquals("202401", week(LocalDate.of(2024, 3, 1)))
    }

    @Test
    fun aFileThatCameOrWentSinceTheLastSearchCounts() {
        val folder = "$MEDIA/WhatsApp Images"
        val first = put("$folder/first.jpg", "first")
        // Long enough ago for what is in it to be remembered.
        storage.resolve(folder).setLastModified(1_000)
        assertNull(find("second"))
        val second = put("$folder/second.jpg", "second")
        assertEquals(second, find("second"))
        first.delete()
        assertNull(find("first"))
    }
}
