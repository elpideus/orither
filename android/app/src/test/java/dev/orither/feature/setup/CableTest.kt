package dev.orither.feature.setup

import dev.orither.feature.access.What
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

private const val SHELL = 2000
private const val AN_APP = 10_123

class CableTest {
    private val off = mutableSetOf<What>()
    private val linked = mutableListOf<String>()
    private var locked = false
    private val cable = Cable(locked = { locked }, link = { it.also(linked::add) }, access = { "[]" }) { things ->
        (things - off).also(off::addAll)
    }

    @Test
    fun onlyAdbsShellIsLetIn() {
        for (caller in listOf(AN_APP, 1000, 99_999, -1)) {
            for (method in Cable.METHODS) {
                assertFailsWith<SecurityException>("$method by $caller") { cable.answer(caller, method, "files") }
            }
        }
        assertEquals(emptySet(), off)
        assertEquals(emptyList(), linked)
        assertEquals("code", cable.answer(SHELL, "link", "code"))
        assertEquals("[]", cable.answer(0, "access", null))
    }

    @Test
    fun aLockedPhoneIsNotLinkedButAnswersTheRest() {
        locked = true
        assertEquals("locked", assertFailsWith<IllegalStateException> { cable.answer(SHELL, "link", "code") }.message)
        assertEquals(emptyList(), linked)
        assertEquals("[]", cable.answer(SHELL, "access", null))
        assertEquals("files", cable.answer(SHELL, "turn-off", "files"))
        locked = false
        assertEquals("code", cable.answer(SHELL, "link", "code"))
    }

    @Test
    fun itTurnsOffWhatThePersonUntickedAndSaysWhatItChanged() {
        assertEquals("touch,typing", cable.answer(SHELL, "turn-off", "touch, typing"))
        assertEquals("app-windows", cable.answer(SHELL, "turn-off", "typing,app-windows"))
        assertEquals(setOf(What.TOUCH, What.TYPING, What.APP_WINDOWS), off)
    }

    @Test
    fun anUnknownThingRefusesTheWhole() {
        assertFailsWith<IllegalArgumentException> { cable.answer(SHELL, "turn-off", "files,fils") }
        assertFailsWith<IllegalArgumentException> { cable.answer(SHELL, "turn-off", "") }
        assertEquals(emptySet(), off)
    }

    @Test
    fun nothingTurnsAThingOnAgain() {
        off += What.entries
        for (method in Cable.METHODS + listOf("turn-on", "allow", "set")) {
            for (what in What.entries) runCatching { cable.answer(SHELL, method, what.id) }
        }
        assertEquals(What.entries.toSet(), off)
        assertFailsWith<UnsupportedOperationException> { cable.answer(SHELL, "turn-on", "files") }
    }
}
