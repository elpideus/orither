package dev.orither.feature.clipboard

import java.util.concurrent.ConcurrentHashMap

/** How many copies back a computer may still read: a new one can come while it reads the files of another. */
private const val READABLE = 4

/**
 * Which copies on this phone go to which computer: each to every one that follows the clipboard,
 * once, and to none of them what a computer put there. So one computer never hears what was copied
 * on another.
 */
internal class Copies {
    /** The last text and files from a computer. */
    @Volatile private var text: String? = null
    @Volatile private var files: Set<String> = emptySet()

    /** What each computer was told last, since Android announces some copies twice. */
    private val told = ConcurrentHashMap<String, String>()

    /** The files of the last copies that each computer was told of. */
    private val offered = ConcurrentHashMap<String, List<Set<String>>>()

    fun came(text: String) {
        this.text = text
    }

    fun came(files: Set<String>) {
        this.files = files
    }

    /** Whether [computer] is to be told of [copy], which has this [text] and these [files]. It is, then. */
    fun goesTo(computer: String, copy: String, text: String?, files: Set<String>): Boolean {
        if ((text != null && text == this.text) || (files.isNotEmpty() && files == this.files)) return false
        if (told.put(computer, copy) == copy) return false
        if (files.isNotEmpty()) offered[computer] = (offered[computer].orEmpty() + listOf(files)).takeLast(READABLE)
        return true
    }

    /** Whether [computer] may read [file]. The engine could read it any other one of this phone. */
    fun mayRead(computer: String, file: String): Boolean = offered[computer].orEmpty().any { file in it }

    /** [computer] follows no more. */
    fun left(computer: String) {
        told -= computer
        offered -= computer
    }
}
