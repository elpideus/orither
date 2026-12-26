package dev.orither.feature.sms

private const val WAYS_KEPT = 50

/** The [way] to answer the conversation with [address], whose id among the texts that arrived is [chat]. */
internal data class Kept<Way>(val address: String, val chat: String, val way: Way)

/**
 * How to answer the conversations read on a computer, by their ids there. Reading takes the
 * notification off the phone, and the person mostly answers after that, so what the notification
 * answered with is kept, in memory. An app may use the same one again for its next notification, and then
 * it leads to that conversation: every one shown takes its own out of here.
 */
internal class KeptWays<Way : Any> {
    private val ways = LinkedHashMap<String, Kept<Way>>()

    @Synchronized
    fun keep(thread: String, kept: Kept<Way>) {
        ways.remove(thread)
        ways[thread] = kept
        if (ways.size > WAYS_KEPT) ways.remove(ways.keys.first())
    }

    /** A notification answers with [way] now. */
    @Synchronized
    fun shown(way: Way) {
        ways.values.removeAll { it.way == way }
    }

    /** Nobody sees any more what notifications answer with. */
    @Synchronized
    fun clear() = ways.clear()

    /** The one for [thread], if that still has the same [address]. */
    @Synchronized
    fun of(thread: String?, address: String): Kept<Way>? = ways[thread]?.takeIf { it.address == address }
}
