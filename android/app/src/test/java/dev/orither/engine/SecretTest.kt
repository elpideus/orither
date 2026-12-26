package dev.orither.engine

import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals

class SecretTest {
    private val home: File = Files.createTempDirectory("orither-secret").toFile()
    private val file = File(home, "engine.secret")

    @AfterTest
    fun away() {
        home.deleteRecursively()
    }

    @Test
    fun itIsKept() {
        val secret = Handshake.secret(file)
        assertEquals(32, secret.size)
        assertContentEquals(secret, Handshake.secret(file))
        assertEquals(listOf("engine.secret"), home.list()!!.toList())
    }

    @Test
    fun anEmptyOneIsMadeAnew() {
        file.writeBytes(ByteArray(0))
        val secret = Handshake.secret(file)
        assertEquals(32, secret.size)
        assertContentEquals(secret, Handshake.secret(file))
    }

    @Test
    fun oneThatCannotBeKeptIsThereAllTheSame() {
        assertEquals(32, Handshake.secret(File(home, "nowhere/engine.secret")).size)
    }
}
