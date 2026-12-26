package dev.orither.feature.share

import kotlin.test.Test
import kotlin.test.assertEquals

class ListOfSentTest {
    private fun sent(number: Int) = Sent("$number.jpg", "pc", number.toLong(), Sent.State.ARRIVED)

    @Test
    fun onlyTheLastFewAreKeptAndTheNewestComesFirst() {
        val all = (1..14).fold(emptyList<Sent>()) { list, number -> list.with(sent(number)) }
        assertEquals((14 downTo 5).map { "$it.jpg" }, all.map { it.name })
    }

    @Test
    fun whatWasWrittenIsReadAgain() {
        val all = listOf(sent(2), Sent(null, "pc", 1, Sent.State.SENT))
        assertEquals(all, sentIn(all.written()))
    }

    @Test
    fun whatWasOnItsWayWhenTheAppEndedDidNotArrive() {
        val going = (1..12).map { Sent("$it.mov", "pc", it.toLong(), Sent.State.GOING) }
        val begun = going + listOf(sent(1), Sent(null, "pc", 1, Sent.State.SENT))
        val one = begun.settled(Sent("1.mov", "pc", 20, Sent.State.ARRIVED))
        // However many wait, none of them is dropped from the list on the disk.
        assertEquals(going.drop(1), one.filter { it.state == Sent.State.GOING })
        assertEquals(listOf("1.mov", "1.jpg", null), one.filter { it.state != Sent.State.GOING }.map { it.name })

        val after = sentIn(one.takeLast(4).written()).afterRestart()
        assertEquals(listOf("12.mov" to Sent.State.FAILED, "1.mov" to Sent.State.ARRIVED, "1.jpg" to Sent.State.ARRIVED, null to Sent.State.SENT), after.map { it.name to it.state })
        assertEquals(SENT_KEPT, one.afterRestart().size)
        assertEquals(after, after.afterRestart())
    }

    @Test
    fun twoFilesOfTheSameNameAreTwo() {
        val twice = List(2) { Sent("a.jpg", "pc", it.toLong(), Sent.State.GOING) }
        val one = twice.settled(Sent("a.jpg", "pc", 5, Sent.State.FAILED))
        assertEquals(listOf(Sent.State.GOING, Sent.State.FAILED), one.map { it.state })
    }

    @Test
    fun aFileThatIsNoListCountsAsNone() {
        assertEquals(emptyList(), sentIn(""))
        assertEquals(emptyList(), sentIn("[{]"))
        assertEquals(emptyList(), sentIn("""[{"name":"a","computer":"b","at":1,"state":"A_LATER_ONE"}]"""))
    }
}
