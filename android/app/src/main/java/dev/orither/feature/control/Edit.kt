package dev.orither.feature.control

/**
 * A text field and what is selected in it, changed the way a keyboard changes it. Before Android 13
 * an accessibility service can only replace the whole text of a field, so this works out the new one.
 */
internal data class Edit(val text: String, val start: Int, val end: Int = start) {
    private val first get() = minOf(start, end)
    private val last get() = maxOf(start, end)

    fun type(typed: String) = Edit(text.replaceRange(first, last, typed), first + typed.length)

    /** What the key [Key.BACKSPACE] and its like take away: the selection, or what is before or after the cursor. */
    fun delete(key: Key, word: Boolean): Edit {
        if (first != last) return Edit(text.removeRange(first, last), first)
        val to = moved(if (key == Key.BACKSPACE) Key.LEFT else Key.RIGHT, first, word)
        return Edit(text.removeRange(minOf(first, to), maxOf(first, to)), minOf(first, to))
    }

    /** The cursor moved, with [select] taking the selection along. */
    fun move(key: Key, select: Boolean, word: Boolean): Edit {
        if (!select && first != last && !word && (key == Key.LEFT || key == Key.RIGHT)) {
            return copy(start = if (key == Key.LEFT) first else last).collapsed()
        }
        val to = moved(key, end, word)
        return if (select) copy(end = to) else Edit(text, to)
    }

    fun selectAll() = Edit(text, 0, text.length)

    private fun collapsed() = Edit(text, start)

    private fun moved(key: Key, from: Int, word: Boolean): Int = when (key) {
        Key.LEFT -> if (word) wordBefore(from) else (from - 1).coerceAtLeast(0).let { if (splits(it)) it - 1 else it }
        Key.RIGHT -> if (word) wordAfter(from) else (from + 1).coerceAtMost(text.length).let { if (splits(it)) it + 1 else it }
        Key.HOME -> if (word) 0 else text.lastIndexOf('\n', from - 1) + 1
        Key.END -> if (word) text.length else text.indexOf('\n', from).takeIf { it >= 0 } ?: text.length
        Key.BACKSPACE, Key.DELETE -> from
    }

    /** Whether [at] is in the middle of a character that takes two. */
    private fun splits(at: Int) = at in 1 until text.length && text[at].isLowSurrogate() && text[at - 1].isHighSurrogate()

    private fun wordBefore(from: Int): Int {
        var at = from
        while (at > 0 && !text[at - 1].isLetterOrDigit()) at--
        while (at > 0 && text[at - 1].isLetterOrDigit()) at--
        return at
    }

    private fun wordAfter(from: Int): Int {
        var at = from
        while (at < text.length && !text[at].isLetterOrDigit()) at++
        while (at < text.length && text[at].isLetterOrDigit()) at++
        return at
    }

    enum class Key { LEFT, RIGHT, HOME, END, BACKSPACE, DELETE }
}
