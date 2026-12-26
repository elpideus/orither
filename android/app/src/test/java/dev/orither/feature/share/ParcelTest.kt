package dev.orither.feature.share

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class ParcelTest {
    private val file = ByteArray(200_000) { it.toByte() }
    private val got = ByteArrayOutputStream()
    private var ended = false
    private var sent = 0

    private fun send(answer: String, out: OutputStream = got, input: InputStream = ByteArrayInputStream(file), size: Long = file.size.toLong()) =
        deliver(input, size, out, { ended = true }, answer.byteInputStream()) { sent += it }

    @Test
    fun aFileCountsAsSentOnceTheComputerSaysWhatItCalledIt() {
        assertEquals("photo (1).jpg", send("""{"saved":"photo (1).jpg"}"""))
        assertContentEquals(file, got.toByteArray())
        assertEquals(file.size, sent)
        assertTrue(ended)
    }

    @Test
    fun aComputerThatSaysNothingHasNotSavedIt() {
        assertFailsWith<IOException> { send("") }
        assertFailsWith<IOException> { send("not json") }
    }

    @Test
    fun theComputersReasonComesThroughAlsoWhenItStopsListeningEarly() {
        val full = object : OutputStream() {
            override fun write(byte: Int) = throw IOException("broken pipe")
            override fun write(bytes: ByteArray, from: Int, count: Int) = throw IOException("broken pipe")
        }
        assertEquals("There is no room for it.", assertFailsWith<Refused> { send("""{"error":"There is no room for it."}""", full) }.message)
        assertEquals("There is no room for it.", assertFailsWith<Refused> { send("""{"error":"There is no room for it."}""") }.message)
    }

    /** The computer said why, and closed before it had every byte: its words arrive, and then the socket breaks. */
    @Test
    fun theReasonIsKeptWhenTheConnectionBreaksRightAfterIt() {
        val words = """{"error":"There is no room for it."}""".toByteArray()
        val reset = object : InputStream() {
            private var said = 0
            override fun read(): Int = if (said < words.size) words[said++].toInt() else throw IOException("connection reset")
            override fun read(into: ByteArray, from: Int, most: Int): Int {
                if (said == words.size) throw IOException("connection reset")
                val count = minOf(most, words.size - said)
                words.copyInto(into, from, said, said + count)
                said += count
                return count
            }
        }
        val refused = assertFailsWith<Refused> { deliver(ByteArrayInputStream(file), file.size.toLong(), got, {}, reset) {} }
        assertEquals("There is no room for it.", refused.message)
    }

    /** The others of the lot must not follow, unlike after a file that has no room. */
    @Test
    fun aCancelAtTheComputerIsNotTheRefusalOfOneFile() {
        val closed = object : OutputStream() {
            override fun write(byte: Int) = throw IOException("broken pipe")
            override fun write(bytes: ByteArray, from: Int, count: Int) = throw IOException("broken pipe")
        }
        val said = """{"error":"Cancelled on the computer","cancelled":true}"""
        assertFailsWith<CalledOff> { send(said, closed) }
        assertFailsWith<CalledOff> { send(said) }
        assertFailsWith<Refused> { send("""{"error":"There is no room for it.","cancelled":false}""") }
    }

    @Test
    fun aFileThatGotShorterOrLongerSinceIsNeverPassedOffAsWhole() {
        assertFailsWith<IOException> { send("", input = ByteArrayInputStream(file, 0, 10)) }
        got.reset()
        send("""{"saved":"x"}""", size = 10)
        assertEquals(10, got.size())
    }
}
