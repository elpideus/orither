package dev.orither.feature.sms

/** How recent a text is new where there is no earlier look to compare with. */
private const val JUST_STORED_MS = 10_000L

/** A text from somebody else, in Android's own store. */
internal data class StoredText(val address: String, val text: String)

/** What the store says after an earlier look: the [new] texts from others by their ids, the oldest first, and the ids of all that are [unread]. */
internal data class Since(val new: Map<Long, StoredText>, val unread: Set<Long>)

/** What a look found: the [new] texts, the oldest first, and whether earlier ones were read on the phone. */
internal data class News(val new: List<StoredText> = emptyList(), val wereRead: Boolean = false)

/** Android's own store of texts, as the engine reads it. */
internal interface TextStore {
    /** Whether the engine runs, and so whether anything can be read. */
    suspend fun isOpen(): Boolean

    /** The id of the newest text, received or sent. */
    suspend fun newest(): Long

    suspend fun since(id: Long): Since

    /** Every conversation, with the newest text from somebody else. */
    suspend fun conversations(): List<Stored>
}

/** Finds the texts that came since the last look at the [store], and whether some were read meanwhile. */
internal class NewTexts(private val store: TextStore) {
    /** The newest text already told about, once known. */
    private var last: Long? = null
    private var unread = emptySet<Long>()

    /**
     * What is new at the time [now]. The first look after the engine starts has
     * none to compare with, so what is there counts as old, except what came only just now: Android
     * may hide its words in the notification, and then nothing else would tell of it.
     */
    suspend fun look(now: Long): News {
        if (!store.isOpen()) {
            // Its notification tells of a text meanwhile.
            last = null
            unread = emptySet()
            return News()
        }
        val known = last
        if (known != null) {
            val since = store.since(known)
            val wereRead = !since.unread.containsAll(unread)
            last = since.new.keys.maxOrNull() ?: known
            unread = since.unread
            return News(since.new.values.toList(), wereRead)
        }
        val newest = store.newest()
        val recent = store.conversations().filter { it.heard != null && it.heard.time >= now - JUST_STORED_MS }
        last = newest
        return News(recent.sortedBy { it.heard!!.time }.map { StoredText(it.address, it.heard!!.text) })
    }
}
