package dev.orither.feature.clipboard

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class CopiesTest {
    private val copies = Copies()

    private fun text(computer: String, text: String) = copies.goesTo(computer, text, text, emptySet())
    private fun files(computer: String, vararg files: String) = copies.goesTo(computer, files.joinToString(), null, files.toSet())

    @Test
    fun everyComputerHearsOfEachCopyOnce() {
        for (computer in listOf("home", "work", "laptop")) {
            assertTrue(text(computer, "hello"), computer)
            // Android announces some twice.
            assertFalse(text(computer, "hello"), computer)
        }
        assertEquals(listOf(true, true), listOf("work", "home").map { files(it, "a.jpg") })
        assertEquals(listOf(true, true), listOf("work", "home").map { text(it, "hello") }, "copied again after something else")
    }

    @Test
    fun whatAComputerPutHereGoesToNone() {
        copies.came("from home")
        copies.came(setOf("a.pdf", "b.pdf"))
        for (computer in listOf("home", "work")) {
            assertFalse(text(computer, "from home"), computer)
            assertFalse(files(computer, "b.pdf", "a.pdf"), computer)
            assertTrue(files(computer, "a.pdf"), computer)
        }
    }

    @Test
    fun aComputerReadsOnlyTheFilesItWasToldOf() {
        assertTrue(files("home", "content://a", "content://b"))
        assertTrue(copies.mayRead("home", "content://b"))
        assertFalse(copies.mayRead("home", "content://sms"))
        assertFalse(copies.mayRead("work", "content://b"), "told to another computer")
        // The next copy comes while it reads the first.
        assertTrue(text("home", "hello") && files("home", "content://c"))
        assertTrue(copies.mayRead("home", "content://a") && copies.mayRead("home", "content://c"))
        repeat(4) { files("home", "content://later/$it") }
        assertFalse(copies.mayRead("home", "content://a"), "long gone")
        copies.left("home")
        assertFalse(copies.mayRead("home", "content://later/3"))
        // What a computer put here is not for others to read.
        copies.came(setOf("content://put"))
        assertFalse(files("home", "content://put") || copies.mayRead("home", "content://put"))
    }

    @Test
    fun aComputerThatComesBackHearsTheNextCopy() {
        assertTrue(text("home", "hello"))
        copies.left("home")
        assertTrue(text("home", "hello"))
    }
}
