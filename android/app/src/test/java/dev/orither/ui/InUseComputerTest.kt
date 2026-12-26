package dev.orither.ui

import dev.orither.link.Device
import dev.orither.link.Peer
import kotlin.test.Test
import kotlin.test.assertEquals

class InUseComputerTest {
    private fun peer(id: String, online: Boolean = false) = Peer(id, Device(id, "desktop"), 1, online)

    @Test
    fun theOnePickedStaysWhileAllAreOnTheirWay() {
        val all = listOf(peer("laptop", online = true), peer("pc"))
        assertEquals("pc", all.inUse("pc", connecting = true)?.id)
        assertEquals("laptop", all.inUse("pc", connecting = false)?.id)
    }

    @Test
    fun withoutAPickItIsOneThatAnswers() {
        assertEquals("pc", listOf(peer("laptop"), peer("pc", online = true)).inUse(null, connecting = true)?.id)
        assertEquals("laptop", listOf(peer("laptop"), peer("pc")).inUse(null, connecting = true)?.id)
        assertEquals("pc", listOf(peer("laptop"), peer("pc")).inUse("pc", connecting = false)?.id)
        assertEquals(null, emptyList<Peer>().inUse("pc", connecting = true))
    }
}
