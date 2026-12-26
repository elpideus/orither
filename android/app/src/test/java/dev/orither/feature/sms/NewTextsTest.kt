package dev.orither.feature.sms

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.test.runTest

private const val NOW = 1_000_000L

class NewTextsTest {
    private val phone = Phone()
    private val texts = NewTexts(phone)

    private suspend fun look(now: Long = NOW) = texts.look(now).new.map(StoredText::text)

    @Test
    fun eachNewTextIsToldOfOnce() = runTest {
        phone.gets("Old", NOW - 60_000)
        assertEquals(emptyList(), look())
        phone.gets("Lunch?", NOW)
        phone.gets("Your code is 482913", NOW, from = "5550188")
        assertEquals(listOf("Lunch?", "Your code is 482913"), look())
        assertEquals(emptyList(), look())
    }

    @Test
    fun theFirstTextAfterTheEngineStartsIsNew() = runTest {
        phone.gets("Old", NOW - 60_000)
        phone.open = false
        assertEquals(emptyList(), look())
        phone.open = true
        phone.gets("Your code is 482913", NOW - 800, from = "5550188")
        assertEquals(listOf("Your code is 482913"), look())
        assertEquals(emptyList(), look())
    }

    @Test
    fun whicheverLookIsFirstTellsOfWhatJustCame() = runTest {
        phone.gets("Old", NOW - 60_000)
        phone.gets("Your code is 482913", NOW - 200, from = "5550188")
        // The regular look, before the one that the notification asks for.
        assertEquals(listOf("Your code is 482913"), look())
        assertEquals(emptyList(), look(NOW + 1_500))
    }

    @Test
    fun theFirstLookMakesNoOldTextNew() = runTest {
        phone.gets("Old", NOW - 60_000)
        assertEquals(emptyList(), look())
    }

    @Test
    fun aTextStoredAfterTheFirstLookIsFoundByTheSecond() = runTest {
        assertEquals(emptyList(), look())
        phone.gets("Your code is 482913", NOW)
        assertEquals(listOf("Your code is 482913"), look())
    }

    @Test
    fun whatCameWhileTheEngineWasAwayIsNotToldOfLater() = runTest {
        assertEquals(emptyList(), look())
        phone.open = false
        phone.gets("Meanwhile", NOW)
        assertEquals(emptyList(), look())
        phone.open = true
        assertEquals(emptyList(), look(NOW + 60_000))
    }

    @Test
    fun aTextReadOnThePhoneIsToldOfOnce() = runTest {
        phone.gets("Old", NOW - 60_000)
        look()
        phone.gets("Lunch?", NOW)
        assertFalse(texts.look(NOW).wereRead)
        phone.unread -= 1
        assertTrue(texts.look(NOW).wereRead)
        assertFalse(texts.look(NOW).wereRead)
    }
}

private class Phone : TextStore {
    private val texts = mutableListOf<Pair<Line, String>>()
    var open = true
    var unread = emptySet<Long>()

    fun gets(text: String, time: Long, from: String = "5550100") {
        texts += Line(text, time, incoming = true) to from
        unread += texts.size.toLong()
    }

    override suspend fun isOpen() = open

    override suspend fun newest() = texts.size.toLong()

    override suspend fun since(id: Long) =
        Since(texts.withIndex().drop(id.toInt()).associate { (index, text) -> index + 1L to StoredText(text.second, text.first.text) }, unread)

    override suspend fun conversations() = texts.groupBy { it.second }.map { (from, all) -> Stored(from, from, isGroup = false, all.last().first) }
}
