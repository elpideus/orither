package dev.orither

import android.content.SharedPreferences
import java.io.File
import java.io.IOException
import java.lang.reflect.Proxy
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class CleanStartTest {
    private val home: File = Files.createTempDirectory("orither-clean").toFile()
    private val phone = Phone(home)

    @AfterTest
    fun away() {
        home.deleteRecursively()
    }

    /** A made-up phone, on which the app ends once [lasts] more steps were done. */
    private class Phone(home: File) : CleanStart.Place {
        override val files = File(home, "files")
        val cache = File(home, "cache")
        override val passing = listOf(cache, File(home, "no_backup"))
        val settings = mutableSetOf<String>()
        val done = mutableListOf<String>()
        var lasts = Int.MAX_VALUE

        private fun step(name: String) {
            check(lasts-- > 0) { "the app ended" }
            done += name
        }

        override fun putBack() = step("put back")

        override fun forget(name: String) {
            step("forget $name")
            settings -= name
        }

        override fun settings(name: String): SharedPreferences {
            lateinit var editor: SharedPreferences.Editor
            editor = proxy { method, arguments ->
                if (method == "remove") step("$name: ${arguments.single()}")
                if (method == "commit") true else editor
            }
            return proxy { _, _ -> editor }
        }

        private inline fun <reified T> proxy(crossinline answer: (String, Array<out Any?>) -> Any?): T =
            Proxy.newProxyInstance(T::class.java.classLoader, arrayOf(T::class.java)) { _, method, arguments -> answer(method.name, arguments.orEmpty()) } as T

        /** As 0.6.5 left it. */
        fun old() {
            for (name in listOf("link/identity.key", "link/peers.json", "engine.secret", "adb/key.pem", "whatsapp.json", "mine.txt", "datastore/mine")) put(File(files, name))
            put(File(cache, "update.apk"))
            settings += listOf("helper", "key-limit", "nearby", "own-adb", "watch", "handoff", "files")
        }

        fun put(file: File) {
            file.parentFile!!.mkdirs()
            file.writeText("old")
        }
    }

    private fun left() = home.walk().filter { it.isFile }.map { it.relativeTo(home).path }.toSet()

    @Test
    fun whatAnOlderVersionKeptGoesAndWhatIsNotNamedStays() {
        phone.old()
        assertTrue(CleanStart(phone).begin())
        assertEquals(setOf("files/data-form", "files/mine.txt", "files/datastore/mine"), left())
        assertEquals(setOf("handoff", "files"), phone.settings)
        assertEquals("put back", phone.done.first())
        assertTrue("handoff: last" in phone.done)
    }

    @Test
    fun itHappensOnce() {
        phone.files.mkdirs()
        assertTrue(CleanStart(phone).begin())
        phone.done.clear()
        phone.old()
        val before = left()
        assertFalse(CleanStart(phone).begin())
        assertEquals(before, left())
        assertTrue(phone.done.isEmpty())
    }

    @Test
    fun oneThatEndedInTheMiddleIsBegunAgain() {
        phone.old()
        CleanStart(phone).begin()
        val steps = phone.done.size
        for (lasted in 0 until steps) {
            File(phone.files, "data-form").delete()
            phone.old()
            phone.lasts = lasted
            assertFailsWith<IllegalStateException> { CleanStart(phone).begin() }
            assertFalse(File(phone.files, "data-form").exists())
            phone.lasts = Int.MAX_VALUE
            assertTrue(CleanStart(phone).begin())
            assertEquals(setOf("files/data-form", "files/mine.txt", "files/datastore/mine"), left())
            assertEquals(setOf("handoff", "files"), phone.settings)
        }
    }

    @Test
    fun withTheStorageFullItStartsAndTheMarkComesBeforeAnythingNewIsKept() {
        phone.old()
        val part = File(phone.files, "data-form.part").apply { mkdirs() }
        assertTrue(CleanStart(phone).begin())
        assertEquals(setOf("files/mine.txt", "files/datastore/mine"), left())
        assertFailsWith<IOException> { CleanStart(phone).finish() }
        part.delete()
        CleanStart(phone).finish()
        phone.put(File(phone.files, "link/peers.json"))
        assertFalse(CleanStart(phone).begin())
        assertTrue("files/link/peers.json" in left())
    }

    @Test
    fun aLinkGoesAndWhatItLeadsToStays() {
        phone.old()
        val elsewhere = File(home, "elsewhere/photo.jpg").also(phone::put)
        Files.createSymbolicLink(File(phone.files, "link/pictures").toPath(), elsewhere.parentFile!!.toPath())
        Files.createSymbolicLink(File(phone.cache, "photo.jpg").toPath(), elsewhere.toPath())
        CleanStart(phone).begin()
        assertTrue(elsewhere.exists())
        assertFalse(File(phone.files, "link").exists())
        assertEquals(emptyList(), phone.cache.list()!!.toList())
    }
}
