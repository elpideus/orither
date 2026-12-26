package dev.orither.feature.sms

import java.io.File
import kotlin.math.abs
import kotlinx.serialization.json.Json

/** How many texts put away while Android's store could not be read are kept to be found there later. */
private const val UNSETTLED_KEPT = 50

/**
 * The newest text from somebody else that a notification of the SMS app shows. Its [text] is null
 * where Android hides the words from Orither, and its [address] where the notification has no number.
 */
internal data class Newest(val text: String?, val time: Long, val address: String?)

internal fun Chat.newest(): Newest? =
    lines.filter(Line::incoming).maxByOrNull(Line::time)?.let { Newest(it.text, it.time, address.takeIf { hasNumber }) }

/**
 * Which of the [stored] conversations it is in: the only one whose newest text it is, or else the
 * only one with its number. Good enough to call a text seen, and never to answer it.
 */
internal fun Newest.among(stored: List<Stored>, isSame: (String, String) -> Boolean): Stored? =
    stored.singleOrNull { isNewestOf(it) } ?: address?.let { number -> stored.singleOrNull { !it.isGroup && isSame(it.address, number) } }

internal fun Newest.isNewestOf(stored: Stored): Boolean =
    stored.heard != null && abs(stored.heard.time - time) <= STORED_WITHIN_MS && (text == null || text.trim() == stored.heard.text.trim())

/** When it came, by the store's clock where it is the newest there. */
internal fun Newest.timeIn(stored: Stored): Long = if (isNewestOf(stored)) stored.heard!!.time else time

/**
 * Up to when each conversation in Android's store was seen: read on a computer, or put away with its
 * notification. The store calls a text unread until the SMS app has shown it, and lets no other app
 * change that, so Orither keeps this in the [file] of its own.
 */
internal class Seen(private val file: File) {
    private val until = runCatching { Json.decodeFromString<Map<String, Long>>(file.readText()) }.getOrDefault(emptyMap()).toMutableMap()
    private val unsettled = ArrayDeque<Newest>()

    /** How many of the texts of [thread] that came at these [times] the person has not seen. */
    @Synchronized
    fun unseen(thread: String, times: List<Long>): Int = times.count { it > (until[thread] ?: 0) }

    /** The person has seen [thread] up to its text of [time]. Returns whether that is news. */
    @Synchronized
    fun saw(thread: String, time: Long): Boolean {
        if (time <= (until[thread] ?: 0)) return false
        until[thread] = time
        file.writeText(Json.encodeToString(until.toMap()))
        return true
    }

    /** The person put the notification of [newest] away. Which conversation that was, [settle] finds. */
    @Synchronized
    fun putAway(newest: Newest) {
        unsettled += newest
        if (unsettled.size > UNSETTLED_KEPT) unsettled.removeFirst()
    }

    @Synchronized
    fun settle(stored: List<Stored>, isSame: (String, String) -> Boolean) {
        for (newest in unsettled) {
            val one = newest.among(stored, isSame) ?: continue
            saw(one.id, newest.timeIn(one))
        }
        unsettled.clear()
    }
}
