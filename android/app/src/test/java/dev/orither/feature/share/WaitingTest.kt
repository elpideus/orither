package dev.orither.feature.share

import java.io.File
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class WaitingTest {
    @get:Rule val temporary = TemporaryFolder()
    private lateinit var folder: File
    private lateinit var waiting: Waiting

    @Before
    fun start() {
        folder = temporary.root.resolve("waiting")
        waiting = Waiting(folder)
    }

    /** The same folder after the app has ended. */
    private fun again() = Waiting(folder).also { it.load() }

    private fun keep(vararg files: Pair<String, String>) = waiting.keep("pc", files.map { it.first to it.second.byteInputStream() }, 5) {}

    @Test
    fun whatWaitsIsStillThereAfterARestart() {
        waiting.keep("laptop", "some words", 9)
        keep("a.txt" to "one", "a.txt" to "two")
        val (files, text) = again().all.value
        assertEquals(listOf("a.txt", "a.txt"), files.files.values.toList())
        assertEquals(listOf("one", "two"), files.files.keys.map { waiting.file(files, it).readText() })
        assertEquals("some words" to "laptop", text.text to text.computer)
    }

    @Test
    fun aFileThatHasGoneDoesNotGoAgain() {
        keep("a.txt" to "one", "b.txt" to "two")
        val lot = waiting.all.value.single()
        waiting.done(lot.id, "0")
        assertEquals(mapOf("1" to "b.txt"), again().all.value.single().files)
        waiting.done(lot.id, "1")
        assertTrue(again().all.value.isEmpty())
        assertTrue(folder.list().orEmpty().isEmpty())
    }

    @Test
    fun eachFileOfALotIsTakenBackByItself() {
        keep("a.jpg" to "one", "a.jpg" to "two")
        val rows = waiting.all.value.single().rows()
        assertEquals(listOf("a.jpg", "a.jpg"), rows.map { it.name })
        waiting.done(rows[1].later!!, rows[1].copy!!)
        assertEquals(listOf(rows[0]), waiting.all.value.single().rows())
    }

    @Test
    fun aLotThatCouldNotBeCopiedWholeLeavesNothing() {
        val broken = object : InputStream() {
            override fun read(): Int = throw IOException("gone")
        }
        assertThrows(IOException::class.java) { waiting.keep("pc", listOf("a" to "one".byteInputStream(), "b" to broken), 5) {} }
        assertTrue(waiting.all.value.isEmpty())
        assertTrue(folder.list().orEmpty().isEmpty())
        // The app ended as it copied.
        folder.resolve("half").mkdirs()
        folder.resolve("half/0").writeText("on")
        assertTrue(again().all.value.isEmpty())
        assertFalse(folder.resolve("half").exists())
    }

    @Test
    fun aClipboardWaitsWithWhatWasCopiedLast() {
        waiting.keep("pc", "shared", 1)
        waiting.keepCopied("pc", "one", 2)
        waiting.keepCopied("laptop", "other", 3)
        waiting.keepCopied("pc", "two", 4)
        assertEquals(listOf("shared" to false, "other" to true, "two" to true), again().all.value.map { it.text to it.copied })
    }

    @Test
    fun textWaitsForADayAndFilesForAWeek() {
        val day = 24 * 60 * 60_000L
        val text = Later("1", "pc", 0, text = "words")
        val files = Later("2", "pc", 0, mapOf("0" to "a.txt"))
        assertFalse(text.isOver(day))
        assertTrue(text.isOver(day + 1))
        assertFalse(files.isOver(7 * day))
        assertTrue(files.isOver(7 * day + 1))
    }
}
