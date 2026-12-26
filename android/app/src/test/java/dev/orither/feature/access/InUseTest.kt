package dev.orither.feature.access

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.flow.first

class InUseTest {
    private var time = 0L
    private val uses = InUse(CoroutineScope(Dispatchers.Unconfined)) { time }
    private val open = mutableSetOf<String>()

    private fun carry(name: String, what: What, peer: String, at: Long = time) {
        time = at
        open += name
        uses.add(what, peer, { name in open }) { open -= name }
    }

    @Test
    fun aPictureAndItsSoundAreOneUseSinceTheFirst() {
        carry("picture", What.SCREEN, "pc", at = 10)
        carry("sound", What.SCREEN, "pc", at = 12)
        carry("sound of the pc", What.SPEAKER, "pc", at = 20)
        assertEquals(listOf(Use(What.SPEAKER, "pc", 20), Use(What.SCREEN, "pc", 10)), uses.now.value)
        open -= "picture"
        assertTrue(uses.look())
        assertEquals(2, uses.now.value.size, "its sound still runs")
    }

    @Test
    fun whatEndsByItselfIsGoneSoon() = runBlocking {
        carry("camera", What.CAMERA, "pc")
        open.clear()
        withTimeout(5_000) { uses.now.first { it.isEmpty() } }
        assertFalse(uses.look())
        // And the next one is looked after again.
        carry("camera", What.CAMERA, "pc")
        open.clear()
        withTimeout(5_000) { uses.now.first { it.isEmpty() } }
        Unit
    }

    @Test
    fun stoppingEndsAllOfItForThatComputerOnly() {
        carry("picture", What.SCREEN, "pc")
        carry("sound", What.SCREEN, "pc")
        carry("other", What.SCREEN, "laptop")
        uses.stop(uses.now.value.first { it.peer == "pc" })
        assertEquals(setOf("other"), open)
        assertEquals(listOf("laptop"), uses.now.value.map { it.peer })
    }
}
