package dev.orither.feature.sms

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** An address book of made-up people. A contact's link is "contact:" and their id. */
internal class Book(private val entries: Map<Contact, List<String>> = emptyMap()) : People {
    override fun of(number: String) = entries.filterValues { number in it }.keys.toList()
    override fun at(uri: String) = entries.keys.find { uri == "contact:${it.id}" }
    override fun named(name: String) = entries.keys.filter { it.name == name }
    override fun numbers(contact: Contact) = entries[contact].orEmpty()
}

/** Which stored conversation a notification without a number is about. A text to the wrong person cannot be taken back. */
class StoredTest {
    private val maria = Contact(1, "Maria")
    private val carla = Contact(2, "Carla")
    private val alex = Contact(3, "Alex")
    private val otherAlex = Contact(4, "Alex")
    private val book = Book(mapOf(maria to listOf("5550101"), carla to listOf("5550102", "5550103"), alex to listOf("5550104"), otherAlex to listOf("5550105")))
    private val arrived = Arrived()

    private fun heard(text: String, time: Long = NOW) = Line(text, time, incoming = true)

    private fun stored(id: String, number: String, text: String, time: Long = NOW, group: Boolean = false) = Stored(id, number, group, heard(text, time))

    private fun told(who: Contact, text: String, link: Boolean = true, key: String = "key", time: Long = NOW, group: Boolean = false, shortcut: String? = "9", title: String = who.name) =
        Told(key, shortcut, title, group, listOf(Writer(who.name, "contact:${who.id}".takeIf { link })), listOf(heard(text, time)))

    private fun chat(told: Told, people: People = book) = chatOf(told, { it }, people)!!

    private fun of(told: Told, vararg stored: Stored) = storedAs(chat(told), stored.toList(), book)?.id

    private fun show(told: Told) = arrived.take(told.key, chat(told))

    private fun target(address: String, thread: String?) = arrived.target(address, thread) { one, other -> one == other }

    @Test
    fun aSavedContactsTextIsTheStoredOneWithTheSameWords() {
        for (link in listOf(true, false)) assertEquals("1", of(told(maria, "Lunch?", link), stored("1", "5550101", "Lunch?"), stored("2", "5550199", "Hi")))
    }

    @Test
    fun twoContactsOfOneNameAreNeverTold() {
        val both = arrayOf(stored("4", "5550104", "Lunch?"), stored("5", "5550105", "Hi"))
        for (link in listOf(true, false)) {
            assertNull(of(told(alex, "Lunch?", link), *both))
            // Not even while only one of the two ever wrote, or without the engine by the only number of one.
            assertNull(of(told(alex, "Lunch?", link), both[0]))
            assertNull(chat(told(alex, "Lunch?", link)).listed)
        }
    }

    @Test
    fun theNumberHasToBeThatContacts() {
        assertNull(of(told(maria, "Lunch?"), stored("2", "5550102", "Lunch?")))
        assertNull(of(told(maria, "Lunch?"), stored("9", "5550199", "Lunch?")))
        // The app's link to a contact counts, and not the name they have there by now.
        val renamed = Book(mapOf(Contact(1, "Maria Rossi") to listOf("5550101"), Contact(8, "Maria") to listOf("5550108")))
        val chat = chat(told(maria, "Lunch?"), renamed)
        assertEquals("1", storedAs(chat, listOf(stored("1", "5550101", "Lunch?"), stored("8", "5550108", "Lunch?")), renamed)?.id)
    }

    @Test
    fun theNewestTextFromThemHasToBeTheSame() {
        assertNull(of(told(maria, "Lunch?"), stored("1", "5550101", "Lunch")))
        assertNull(of(told(maria, "Lunch?"), stored("1", "5550101", "Lunch?", NOW - 60_000)))
        assertEquals("1", of(told(maria, "Lunch?"), stored("1", "5550101", "Lunch?\n", NOW - 900)))
        assertNull(of(told(maria, "Lunch?"), Stored("1", "5550101", isGroup = false, heard = null)))
        // An older line that is the same says nothing.
        val goesOn = told(maria, "Lunch?").copy(lines = listOf(heard("Lunch?"), heard("Over the internet", NOW + 5_000)))
        assertNull(of(goesOn, stored("1", "5550101", "Lunch?")))
        // What was answered since is not theirs.
        val answered = told(maria, "Lunch?").copy(lines = listOf(heard("Lunch?"), Line("At one", NOW + 60_000, incoming = false)))
        assertEquals("1", of(answered, stored("1", "5550101", "Lunch?")))
    }

    @Test
    fun aContactsTwoNumbersAreToldByTheText() {
        assertEquals("3", of(told(carla, "Hi"), stored("2", "5550102", "Lunch?"), stored("3", "5550103", "Hi")))
        // The same words from both at once leave it open.
        assertNull(of(told(carla, "Ok"), stored("2", "5550102", "Ok"), stored("3", "5550103", "Ok", NOW + 2_000)))
        assertNull(chat(told(carla, "Hi")).listed)
    }

    @Test
    fun aGroupIsNobodys() {
        assertNull(of(told(maria, "Hi", group = true), stored("1", "5550101", "Hi")))
        assertNull(of(told(maria, "Hi"), stored("1", "5550101", "Hi", group = true)))
        // A title that is not the writer's is a group's, whether or not the app says so.
        assertNull(of(told(maria, "Hi", title = "Maria, Carla"), stored("1", "5550101", "Hi")))
        val two = told(maria, "Hi").copy(writers = listOf(Writer("Maria", "contact:1"), Writer("Carla", "contact:2")))
        assertNull(of(two, stored("1", "5550101", "Hi")))
    }

    @Test
    fun aLinkThatLeadsNowhereIsNotMadeUpForByTheName() {
        assertNull(of(told(maria, "Hi").copy(writers = listOf(Writer("Maria", "contact:77"))), stored("1", "5550101", "Hi")))
    }

    @Test
    fun twoNotificationsForOneConversationSayNothing() {
        val store = listOf(stored("1", "5550101", "Hi"))
        show(told(maria, "Hi", key = "a", shortcut = "9"))
        assertEquals("a", arrived.targetsIn(store, book).getValue("1").key)
        show(told(maria, "Hi", key = "b", shortcut = "10"))
        assertTrue(arrived.targetsIn(store, book).isEmpty())
    }

    @Test
    fun justBeforeSendingItHasToBeTrueStill() {
        val store = listOf(stored("1", "5550101", "Lunch?"))
        show(told(maria, "Lunch?"))
        val target = arrived.targetsIn(store, book).getValue("1")
        fun isStill(told: Told, stored: List<Stored> = store, people: People = book) = arrived.isStill(target, chat(told, people), stored, people)
        assertTrue(isStill(told(maria, "Lunch?")))
        // Another text came, in the notification or in the store.
        assertFalse(isStill(told(maria, "Never mind", time = NOW + 20_000)))
        assertFalse(isStill(told(maria, "Lunch?"), listOf(stored("1", "5550101", "Never mind", NOW + 20_000))))
        // The notification is about somebody else now, or the store could not be read.
        assertFalse(isStill(told(carla, "Lunch?")))
        assertFalse(isStill(told(maria, "Lunch?"), emptyList()))
        // Somebody of the same name was added meanwhile.
        val two = Book(mapOf(maria to listOf("5550101"), Contact(9, "Maria") to listOf("5550109")))
        assertFalse(isStill(told(maria, "Lunch?"), people = two))
    }

    @Test
    fun aStoredConversationIsNotFoundByAName() {
        show(told(maria, "Lunch?"))
        // Android keeps a sender without a number under its name, and that is not the contact of that name.
        assertEquals(Target.None, target("Maria", "7"))
        assertEquals(Target.None, target("5550101", "1"))
        assertTrue(arrived.isUnclear("Maria", emptyList()))
        assertFalse(arrived.isUnclear("Maria", arrived.targetsIn(listOf(stored("1", "5550101", "Lunch?")), book).values))
        assertFalse(arrived.isUnclear("Carla", emptyList()))
    }

    @Test
    fun withoutTheEngineAContactsOnlyNumberIsShown() {
        show(told(maria, "Lunch?"))
        val chat = arrived.all.single()
        assertEquals("5550101", chat.listed)
        // It leads to this conversation only for a computer that shows this one.
        assertEquals(chat.id, (target("5550101", chat.id) as Target.One).chat.id)
        assertEquals(Target.None, target("5550101", "new:4"))
        assertEquals(Target.None, target("5550101", null))
        // A sender who only calls themselves Maria does not get her number.
        assertNull(chat(told(maria, "Lunch?", link = false)).listed)
    }

    @Test
    fun theNumberThatShowedHasToBeTheirsStill() {
        show(told(maria, "Lunch?", shortcut = null))
        val shown = arrived.all.single()
        val target = target("5550101", shown.id) as Target.One
        fun isStill(told: Told) = arrived.isStill(target, chat(told), emptyList(), book)
        assertTrue(isStill(told(maria, "Lunch?", shortcut = null)))
        // Somebody who only calls themselves Maria, in the same notification.
        assertFalse(isStill(told(maria, "Lunch?", shortcut = null, link = false)))
    }

    private companion object {
        const val NOW = 1_700_000_000_000
    }
}
