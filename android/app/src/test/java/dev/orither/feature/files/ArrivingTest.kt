package dev.orither.feature.files

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ArrivingTest {
    private val folder: File = kotlin.io.path.createTempDirectory("arriving").toFile()

    private val noted = mutableSetOf<File>()
    private val halves = object : Halves {
        override fun add(half: File) {
            // Before there is anything to forget.
            assertFalse(half.exists())
            noted += half
        }

        override fun remove(half: File) {
            assertFalse(half.exists())
            noted -= half
        }
    }

    @AfterTest
    fun clear() {
        folder.deleteRecursively()
    }

    private fun arrive(name: String, text: String, taken: Taken = Taken.NUMBER) = Arriving(folder, name, taken, halves).use {
        it.half.writeText(text)
        it.keep()
    }

    private fun there() = folder.list().orEmpty().sorted()

    @Test
    fun aNameThatIsTakenGetsANumber() {
        assertEquals("photo.jpg", arrive("photo.jpg", "one").name)
        assertEquals("photo (1).jpg", arrive("photo.jpg", "two").name)
        assertEquals("photo (2).jpg", arrive("photo.jpg", "three").name)
        assertEquals("one", folder.resolve("photo.jpg").readText())
        assertEquals(listOf("notes", "notes (1)"), listOf(arrive("notes", "").name, arrive("notes", "").name))
        assertEquals(listOf(".profile", ".profile (1)"), listOf(arrive(".profile", "").name, arrive(".profile", "").name))
    }

    @Test
    fun anEditedFileTakesThePlaceOfTheOldOne() {
        arrive("notes.txt", "old")
        assertEquals("notes.txt", arrive("notes.txt", "new", taken = Taken.REPLACE).name)
        assertEquals("new", folder.resolve("notes.txt").readText())
        assertEquals(listOf("notes.txt"), there())
    }

    /** What the computer hears after sending [text], having said that [size] bytes come. */
    private fun sent(text: String, size: Long = text.length.toLong(), to: File = folder, taken: Taken = Taken.NUMBER): String {
        val heard = ByteArrayOutputStream()
        answer(heard) { save(text.byteInputStream(), size, to, "notes.txt", taken, halves) }
        return heard.toString()
    }

    @Test
    fun theSameFileCopiedTwiceIsThereOnce() {
        val big = "n".repeat(200_000)
        assertEquals("report.pdf", arrive("report.pdf", big, Taken.REUSE).name)
        assertEquals("report.pdf", arrive("report.pdf", big, Taken.REUSE).name)
        repeat(2) { assertEquals("report (1).pdf", arrive("report.pdf", big.dropLast(1) + "m", Taken.REUSE).name) }
        assertEquals(big, folder.resolve("report.pdf").readText())
        assertEquals(listOf("report (1).pdf", "report.pdf"), there())
    }

    @Test
    fun oneThatCannotBeReadIsNotTheSame() {
        arrive("report.pdf", "n", Taken.REUSE)
        folder.resolve("report.pdf").setReadable(false)
        assertEquals("report (1).pdf", arrive("report.pdf", "n", Taken.REUSE).name)
    }

    @Test
    fun aFileThatBreaksOffLeavesNothingAndTheOldOneWhole() {
        arrive("notes.txt", "old")
        for (taken in Taken.entries) {
            assertEquals("""{"error":"The file did not come to its end","why":"cut"}""", sent("half", size = 9, taken = taken))
        }
        assertEquals("old", folder.resolve("notes.txt").readText())
        assertEquals(listOf("notes.txt"), there())
    }

    @Test
    fun theComputerHearsTheNameOrWhyNothingWasSaved() {
        assertEquals("""{"saved":"notes.txt"}""", sent("one"))
        assertEquals("""{"saved":"notes (1).txt"}""", sent("two"))
        assertEquals("""{"saved":"notes.txt"}""", sent("three", taken = Taken.REPLACE))
        assertEquals("three", folder.resolve("notes.txt").readText())
        assertEquals("""{"error":"There is not enough room on your phone","why":"no_room"}""", sent("big", size = Long.MAX_VALUE))
        assertEquals("""{"error":"That folder is not on your phone any more","why":"no_folder"}""", sent("lost", to = folder.resolve("gone")))
        folder.setWritable(false)
        assertEquals("""{"error":"Your phone could not save it","why":"failed"}""", sent("refused"))
        folder.setWritable(true)
        assertEquals(listOf("notes (1).txt", "notes.txt"), there())
    }

    @Test
    fun aNameThatIsTooLongIsRefusedBeforeTheFileComes() {
        val name = "é".repeat(200) + ".txt"
        val answer = ByteArrayOutputStream()
        val coming = object : InputStream() {
            override fun read(): Int = error("nothing is read of it")
        }
        answer(answer) { save(coming, 3, folder, name, Taken.NUMBER, halves) }
        assertEquals("""{"error":"Its name is too long for your phone","why":"name_too_long"}""", answer.toString())
        assertEquals(emptyList(), there())
        assertEquals(emptySet(), noted)
        // As long as a name can be.
        assertEquals("a".repeat(255), arrive("a".repeat(255), "whole").name)
    }

    @Test
    fun aCancelHereIsSaidToBeOne() {
        val answer = ByteArrayOutputStream()
        answer(answer) { save("half".byteInputStream(), 9, folder, "a.txt", Taken.NUMBER, halves) { throw Unsaved(Why.CANCELLED) } }
        assertEquals("""{"error":"Cancelled on your phone","why":"cancelled","cancelled":true}""", answer.toString())
        assertEquals(emptyList(), there())
    }

    @Test
    fun aPartFileIsWrittenDownForAsLongAsItIsThere() {
        val first = Arriving(folder, "a", Taken.NUMBER, halves)
        assertEquals(setOf(first.half), noted)
        first.half.writeText("first")
        assertEquals("a", arrive("a", "second").name)
        // Not whole yet, and under no name that a person sees.
        assertEquals(listOf(first.half.name, "a"), there())
        assertTrue(first.half.isHidden)
        assertEquals("a (1)", first.use { it.keep() }.name)
        assertEquals("first", folder.resolve("a (1)").readText())
        assertEquals(emptySet(), noted)
    }

    @Test
    fun aNameIsNoPath() {
        assertEquals(folder.resolve("passwd"), arrive("../../etc/passwd", ""))
        for (name in listOf("", ".", "..", "a/..")) assertFailsWith<Unsaved>(name) { Arriving(folder, name, Taken.NUMBER, halves) }
    }

    @Test
    fun onlyTheWholeFileCounts() {
        val bytes = ByteArray(200_000) { it.toByte() }
        val out = ByteArrayOutputStream()
        copyAll(bytes.inputStream(), out, bytes.size.toLong())
        assertContentEquals(bytes, out.toByteArray())
        copyAll(ByteArray(0).inputStream(), out, 0)
        assertFailsWith<IOException> { copyAll(bytes.inputStream(), ByteArrayOutputStream(), bytes.size + 1L) }
        assertFailsWith<IOException> { copyAll(bytes.inputStream(), ByteArrayOutputStream(), bytes.size - 1L) }
    }
}
