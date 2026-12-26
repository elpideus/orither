package dev.orither.feature.control

import dev.orither.feature.control.Edit.Key
import kotlin.test.Test
import kotlin.test.assertEquals

class EditTest {
    @Test
    fun typingGoesInAtTheCursorAndOverWhatIsSelected() {
        assertEquals(Edit("hello", 5), Edit("helo", 3).type("l").move(Key.END, select = false, word = false))
        assertEquals(Edit("hi you", 2), Edit("hello you", 0, 5).type("hi"))
        assertEquals(Edit("hi you", 2), Edit("hello you", 5, 0).type("hi"))
    }

    @Test
    fun deletingTakesACharacterAWordOrTheSelection() {
        assertEquals(Edit("ab", 2), Edit("abc", 3).delete(Key.BACKSPACE, word = false))
        assertEquals(Edit("bc", 0), Edit("abc", 0).delete(Key.DELETE, word = false))
        assertEquals(Edit("one ", 4), Edit("one two", 7).delete(Key.BACKSPACE, word = true))
        assertEquals(Edit("o", 1), Edit("one", 1, 3).delete(Key.BACKSPACE, word = false))
        assertEquals(Edit("", 0), Edit("", 0).delete(Key.BACKSPACE, word = false))
        // An emoji goes whole.
        assertEquals(Edit("a", 1), Edit("a\uD83D\uDE00", 3).delete(Key.BACKSPACE, word = false))
    }

    @Test
    fun theCursorMovesAndSelects() {
        assertEquals(Edit("abc", 2), Edit("abc", 3).move(Key.LEFT, select = false, word = false))
        assertEquals(Edit("abc", 3, 2), Edit("abc", 3).move(Key.LEFT, select = true, word = false))
        assertEquals(Edit("abc", 0), Edit("abc", 0, 3).move(Key.LEFT, select = false, word = false))
        assertEquals(Edit("one two", 4), Edit("one two", 7).move(Key.LEFT, select = false, word = true))
        assertEquals(Edit("a\nbc\nd", 2), Edit("a\nbc\nd", 3).move(Key.HOME, select = false, word = false))
        assertEquals(Edit("a\nbc\nd", 4), Edit("a\nbc\nd", 3).move(Key.END, select = false, word = false))
        assertEquals(Edit("abc", 0, 3), Edit("abc", 1).selectAll())
    }
}
