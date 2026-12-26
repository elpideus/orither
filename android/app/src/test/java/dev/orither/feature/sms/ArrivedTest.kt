package dev.orither.feature.sms

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ArrivedTest {
    private val arrived = Arrived()

    private fun chat(vararg lines: Line, id: String = "new:1") = Chat(id, "5550100", null, lines.toList())

    private fun from(text: String, time: Long) = Line(text, time, incoming = true)

    @Test
    fun aNotificationThatRepeatsEarlierLinesTellsOnlyTheNewOne() {
        assertEquals(listOf(from("Hello", 1)), arrived.take("key", chat(from("Hello", 1))))
        assertEquals(listOf(from("Lunch?", 2)), arrived.take("key", chat(from("Hello", 1), from("Lunch?", 2))))
        assertEquals(emptyList(), arrived.take("key", chat(from("Hello", 1), from("Lunch?", 2))))
        assertEquals(listOf("Hello", "Lunch?"), arrived["new:1"]!!.lines.map(Line::text))
    }

    @Test
    fun theSameWordsLaterAreAnotherText() {
        arrived.take("key", chat(from("Ok", 1)))
        assertEquals(listOf(from("Ok", 2)), arrived.take("key", chat(from("Ok", 1), from("Ok", 2))))
    }

    @Test
    fun whatWasSentHereIsKeptOnceThoughTheNotificationShowsItToo() {
        arrived.take("key", chat(from("Lunch?", 1_000)))
        arrived.sent("new:1", "At one", 5_000)
        assertEquals(emptyList(), arrived.take("key", chat(from("Lunch?", 1_000), Line("At one", 5_400, incoming = false))))
        assertEquals(listOf("Lunch?", "At one"), arrived["new:1"]!!.lines.map(Line::text))
    }

    @Test
    fun theNewestConversationComesFirstAndTheOldestGoes() {
        for (n in 1..60) arrived.take("key", chat(from("Hello", n.toLong()), id = "new:$n"))
        assertEquals("new:60", arrived.all.first().id)
        assertEquals("new:11", arrived.all.last().id)
    }

    @Test
    fun whatTheNotificationShowsWaitsUntilItIsSeen() {
        arrived.take("key", chat(from("Hello", 1), from("Lunch?", 2)))
        assertEquals(2, arrived.waiting("new:1"))
        assertTrue(arrived.saw("new:1", 2))
        assertFalse(arrived.saw("new:1", 2))
        assertEquals(0, arrived.waiting("new:1"))
        // The SMS app shows the earlier ones again with the next.
        arrived.take("key", chat(from("Hello", 1), from("Lunch?", 2), from("At one?", 3)))
        assertEquals(1, arrived.waiting("new:1"))
        arrived.gone("key")
        assertEquals(0, arrived.waiting("new:1"))
    }

    private fun told(title: String, key: String, text: String = "Hello $key", shortcut: String? = null, group: Boolean = false, vararg writers: Writer) =
        Told(key, shortcut, title, group, writers.toList(), listOf(from(text, text.hashCode().toLong())))

    private fun show(told: Told): String {
        arrived.take(told.key, chat(told))
        return arrived.all.first { chat -> chat.lines.any { it == told.lines.last() } }.id
    }

    private fun chat(told: Told, people: People = Book()) = chatOf(told, { it.filter(Char::isDigit) }, people)!!

    @Test
    fun whatAndroidPutsInPlaceOfAHiddenTextIsNobodysConversation() {
        val hidden = "Sensitive notification content hidden"
        val people = Book()
        for (title in listOf("", "Messages", "5550100")) assertNull(chatOf(told(title, "key", hidden, shortcut = "1"), { it }, people, hidden))
        assertEquals("5550100", chatOf(told("5550100", "key", "Hello", shortcut = "1"), { it }, people, hidden)?.address)
        // Before Android 15 there are no such words.
        assertEquals("5550100", chatOf(told("5550100", "key", "Hello", shortcut = "1"), { it }, people, null)?.address)
    }

    private fun target(address: String, thread: String? = null) = arrived.target(address, thread) { one, other -> one == other }

    private fun isStill(target: Target.One, now: Chat) = arrived.isStill(target, now, emptyList(), Book())

    private fun key(target: Target) = (target as Target.One).key

    @Test
    fun twoOfOneNameWithoutShortcutsAreNotAnswered() {
        val one = show(told("Anna", "a"))
        val other = show(told("Anna", "b"))
        assertFalse(one == other)
        for (thread in listOf(one, other, null)) assertEquals(Target.Several, target("Anna", thread))
        // The other's notification goes, and only then does the name say which it is.
        arrived.gone("a")
        assertEquals("b", key(target("Anna", other)))
        assertEquals(Target.Changed, target("Anna", one))
        assertEquals(Target.Changed, target("Anna"))
    }

    @Test
    fun twoOfOneNameWithShortcutsAreNotAnswered() {
        val one = show(told("Anna", "a", shortcut = "1"))
        val other = show(told("Anna", "b", shortcut = "2"))
        assertEquals(listOf("new:1", "new:2"), listOf(one, other))
        for (thread in listOf(one, other, null)) assertEquals(Target.Several, target("Anna", thread))
        arrived.gone("b")
        assertEquals("a", key(target("Anna", one)))
        assertEquals(Target.Changed, target("Anna", other))
    }

    @Test
    fun aGroupAndAPersonOfOneNameAreNotAnsweredByIt() {
        val anna = Writer("Anna", "tel:5550101")
        val person = show(told("Anna", "a", writers = arrayOf(anna)))
        val group = show(told("Anna", "b", group = true, writers = arrayOf(Writer("Ben", "tel:5550102"))))
        assertEquals(Target.Several, target("Anna", group))
        assertEquals(Target.Several, target("Anna", person))
        // Her number is hers alone, and his does not lead to the group.
        assertEquals("a", key(target("5550101", person)))
        assertEquals("a", key(target("5550101", "17")))
        assertEquals(Target.None, target("5550102"))
        // Without a number for her, nothing tells the two apart.
        arrived.gone("a")
        show(told("Anna", "c", writers = arrayOf(Writer("Anna", null))))
        assertEquals(Target.Several, target("Anna", group))
    }

    @Test
    fun aGroupIsNeverOneOfItsMembers() {
        val two = arrayOf(Writer("Anna", "tel:5550101"), Writer("Ben", "tel:5550102"))
        assertEquals("Lunch", chat(told("Lunch", "a", writers = two)).address)
        assertEquals("Lunch", chat(told("Lunch", "a", group = true, writers = two.copyOf(1).requireNoNulls())).address)
        // Nor is a group with digits for a name a number.
        assertFalse(chat(told("2026", "a", group = true)).isSure)
        assertTrue(chat(told("555-0101", "a")).isSure)
    }

    @Test
    fun aNotificationThatGoesOnToAnotherConversationIsNotAnsweredForTheFirst() {
        val first = show(told("Anna", "a", shortcut = "1"))
        show(told("Ben", "a", shortcut = "2"))
        assertEquals(Target.None, target("Anna", first))
        // Of the same name, without anything else that tells them apart, only its lines do.
        val one = show(told("Mum", "m", text = "Hello"))
        val other = show(told("Mum", "m", text = "Bye"))
        assertFalse(one == other)
        assertEquals(Target.Changed, target("Mum", one))
        assertEquals("m", key(target("Mum", other)))
    }

    @Test
    fun aConversationWithOnlyATitleGoesOnWithItsLines() {
        val hello = from("Hello", 1)
        val before = show(Told("m", null, "Mum", false, emptyList(), listOf(hello)))
        assertEquals(before, show(Told("m", null, "Mum", false, emptyList(), listOf(hello, from("Bye", 2)))))
        assertEquals("m", key(target("Mum", before)))
    }

    @Test
    fun whatIsInTheShadeNowDecides() {
        show(told("Anna", "a", shortcut = "1"))
        val target = target("Anna", "new:1") as Target.One
        assertTrue(isStill(target, chat(told("Anna", "a", text = "One more", shortcut = "1"))))
        assertFalse(isStill(target, chat(told("Ben", "a", shortcut = "2"))))
        assertFalse(isStill(target, chat(told("Ben", "a", shortcut = "1"))))
        val mum = show(told("Mum", "m", text = "Hello"))
        assertFalse(isStill(target("Mum", mum) as Target.One, chat(told("Mum", "m", text = "Bye"))))
    }
}
