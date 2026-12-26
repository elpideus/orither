package dev.orither.feature.files

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class PartTest {
    private val folder: File = kotlin.io.path.createTempDirectory("part").toFile()

    @AfterTest
    fun clear() {
        folder.deleteRecursively()
    }

    private fun file(name: String, text: String = name) = folder.resolve(name).apply { writeText(text) }

    @Test
    fun aPartIsAsLongAsAskedForOrAsThereIs() {
        val all = ByteArray(200_000) { it.toByte() }
        // A camera's file gives fewer bytes at a time than one asks for.
        val slow = { object : InputStream() {
            val from = all.inputStream()
            override fun read() = from.read()
            override fun read(to: ByteArray, at: Int, most: Int) = from.read(to, at, minOf(most, 1_000))
        } }
        for (count in listOf(0, 1, 65_536, 65_537, 200_000, 300_000)) {
            val sent = ByteArrayOutputStream().also { copySome(slow(), it, count.toLong()) }
            assertContentEquals(all.copyOf(minOf(count, all.size)), sent.toByteArray(), "$count")
        }
    }

    @Test
    fun aFileMovesAndNeverOverAnother() {
        val trip = folder.resolve("Trip").apply { mkdir() }
        assertEquals(trip.resolve("a.jpg"), moved(file("a.jpg"), trip, "a.jpg"))
        assertEquals("a (1).jpg", moved(file("a.jpg", "another"), trip, "a.jpg").name)
        assertEquals(listOf("a.jpg", "another"), listOf("a.jpg", "a (1).jpg").map { trip.resolve(it).readText() })
        assertEquals(listOf("Trip"), folder.list()!!.toList())
    }

    @Test
    fun aFileGetsAnotherNameWhereItIs() {
        val file = file("a.jpg")
        assertEquals(file, moved(file, folder, "a.jpg"))
        assertEquals("b.jpg", moved(file, folder, "b.jpg").name)
        file("c.jpg")
        assertEquals("c (1).jpg", moved(folder.resolve("b.jpg"), folder, "c.jpg").name)
    }

    @Test
    fun aFolderDoesNotGoIntoItself() {
        val inner = folder.resolve("outer/inner").apply { mkdirs() }
        val outer = inner.parentFile!!
        assertFailsWith<IllegalStateException> { moved(outer, inner, "outer") }
        assertFailsWith<IllegalStateException> { moved(outer, outer, "outer") }
        assertTrue(inner.isDirectory)
    }

    @Test
    fun aNameLeadsNowhereElse() {
        for (name in listOf("", ".", "..", "../up", "a/b")) assertEquals(Why.NO_NAME, assertFailsWith<Unsaved> { within(folder, name) }.why, name)
        assertEquals(Why.NO_FOLDER, assertFailsWith<Unsaved> { within(folder.resolve("gone"), "a") }.why)
        assertEquals(Why.NAME_TOO_LONG, assertFailsWith<Unsaved> { within(folder, "a".repeat(300)) }.why)
    }
}
