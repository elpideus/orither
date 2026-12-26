package dev.orither.link

import androidx.test.platform.app.InstrumentationRegistry
import kotlin.test.assertEquals
import org.junit.Test

/** The lasting notice, by how many computers are connected. */
class ConnectedWordsTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun namesTwoAndCountsMore() {
        val names = listOf("home-pc", "work-pc", "laptop")
        assertEquals(
            listOf("Looking for your computer", "Connected to home-pc", "Connected to home-pc and work-pc", "Connected to 3 computers"),
            (0..3).map { context.connectedWords(names.take(it)) },
        )
    }
}
