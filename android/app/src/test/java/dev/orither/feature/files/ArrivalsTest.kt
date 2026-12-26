package dev.orither.feature.files

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

private const val BIG = 10_000_000

@OptIn(ExperimentalCoroutinesApi::class)
class ArrivalsTest {
    private val coming = mutableListOf<Lot>()
    private val over = mutableListOf<Lot>()
    private val gone = mutableListOf<String>()
    private var online = true
    private var key = ""

    private fun TestScope.arrivals() = Arrivals(
        object : ArrivalSigns {
            override fun coming(key: String, lot: Lot) {
                this@ArrivalsTest.key = key
                coming += lot
            }

            override fun cancelled(key: String) {
                gone += key
            }

            override fun over(key: String, lot: Lot) {
                over += lot
            }
        },
        backgroundScope,
        clock = { currentTime },
        online = { online },
    )

    /** The next file of [peer], one of [count] in a lot if it says so. */
    private fun Arrivals.file(name: String, size: Int = BIG, count: Int? = null, peer: String = "pc") = begin(
        peer,
        buildJsonObject {
            put("name", name)
            put("size", size)
            count?.let {
                put("batch", "7")
                put("count", it)
            }
        },
    )

    @Test
    fun aSmallFileIsOnlyNamedOnceItIsThere() = runTest {
        val file = arrivals().file("note.txt", 3_000)
        advanceTimeBy(5_000)
        file.got(3_000)
        file.saved(File("/a/note.txt"))
        advanceTimeBy(2_000)
        assertEquals(emptyList(), coming)
        assertEquals(listOf("note.txt"), over.single().saved.map { it.name })
    }

    @Test
    fun aBigFileShowsHowFarItIs() = runTest {
        val file = arrivals().file("film.mp4")
        advanceTimeBy(600)
        assertEquals(emptyList(), coming)
        file.got(BIG / 4)
        advanceTimeBy(600)
        assertEquals(0.25f, coming.last().part)
        assertEquals(1, coming.last().count)
        file.got(BIG / 4)
        advanceTimeBy(600)
        assertEquals(0.5f, coming.last().part)
    }

    @Test
    fun filesThatFollowEachOtherAreOneNotice() = runTest {
        val arrivals = arrivals()
        for (name in listOf("a", "b", "c")) {
            arrivals.file(name).saved(File("/x/$name"))
            advanceTimeBy(1_000)
        }
        assertEquals(emptyList(), over)
        advanceTimeBy(1_000)
        assertEquals(listOf("a", "b", "c"), over.single().saved.map { it.name })
        assertEquals(3, over.single().count)
        // What comes later is another.
        arrivals.file("d").saved(File("/x/d"))
        advanceTimeBy(2_000)
        assertEquals(listOf("d"), over.last().saved.map { it.name })
    }

    @Test
    fun aCountedLotIsOverWithItsLastFile() = runTest {
        val arrivals = arrivals()
        arrivals.file("a", count = 2).saved(File("/x/a"))
        // However long the second takes to come.
        val second = arrivals.file("b", count = 2)
        second.got(BIG / 2)
        advanceTimeBy(1_100)
        assertEquals(0.75f, coming.last().part)
        second.saved(File("/x/b"))
        advanceTimeBy(1)
        assertEquals(2, over.single().saved.size)
    }

    @Test
    fun twoComputersAreTwoNotices() = runTest {
        val arrivals = arrivals()
        arrivals.file("a").saved(File("/x/a"))
        arrivals.file("b", peer = "laptop").saved(File("/x/b"))
        advanceTimeBy(2_000)
        assertEquals(setOf("pc", "laptop"), over.map { it.peer }.toSet())
    }

    @Test
    fun aCancelEndsWhatComesAndWhatFollows() = runTest {
        val arrivals = arrivals()
        val first = arrivals.file("a")
        var stopped = 0
        first.onCancel { stopped++ }
        advanceTimeBy(1_100)
        arrivals.cancel(key)
        assertEquals(1, stopped)
        assertEquals(listOf(key), gone)
        assertFailsWith<Unsaved> { first.got(1) }
        first.failed(Why.CANCELLED)
        // Its computer sends the next before it has read the answer.
        val second = arrivals.file("b")
        second.onCancel { stopped++ }
        assertEquals(2, stopped)
        assertEquals(Why.CANCELLED, assertFailsWith<Unsaved> { second.got(1) }.why)
        second.failed(Why.CANCELLED)
        advanceTimeBy(2_000)
        assertEquals("a" to Why.CANCELLED, over.single().problem)
        assertTrue(over.single().saved.isEmpty())
    }

    @Test
    fun aFileThatWasCutSaysWho() = runTest {
        val arrivals = arrivals()
        arrivals.file("a").failed(Why.CUT)
        advanceTimeBy(2_000)
        assertEquals(Why.CUT, over.last().problem?.second)
        arrivals.file("b").failed(Why.CUT)
        online = false
        advanceTimeBy(2_000)
        assertEquals(Why.BROKE_OFF, over.last().problem?.second)
    }

    @Test
    fun theFirstProblemIsTheOneThatIsTold() = runTest {
        val arrivals = arrivals()
        arrivals.file("a").saved(File("/x/a"))
        arrivals.file("b").failed(Why.NAME_TOO_LONG)
        arrivals.file("c").failed(Why.NO_ROOM)
        advanceTimeBy(2_000)
        val lot = over.single()
        assertEquals(Triple(1, 2, 3), Triple(lot.saved.size, lot.lost, lot.count))
        assertEquals("b" to Why.NAME_TOO_LONG, lot.problem)
    }
}
