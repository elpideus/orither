package dev.orither.feature.sms

import kotlin.math.abs

/** What an [Arrived] conversation's id starts with, unlike the numbers Android's own store has. */
internal const val ARRIVED = "new:"

private const val CHATS_KEPT = 50
private const val LINES_KEPT = 100

/** How far apart the phone's clock and the SMS app may put the same text sent from here. */
private const val SAME_WITHIN_MS = 60_000L

/** How far apart the SMS app's notification and Android's own store may put the same text from somebody else. */
internal const val STORED_WITHIN_MS = 10_000L

/** One text of a conversation. */
internal data class Line(val text: String, val time: Long, val incoming: Boolean)

/**
 * A conversation in the phone's SMS app. [address] is its number, or its title where Android gives
 * no number ([hasNumber]). Only a title does not say which conversation it is ([isSure]): two people
 * can have one name. Without a number, [person] is the contact it is with, if that is certain, and
 * [listed] their number, if they have only one.
 */
internal data class Chat(
    val id: String,
    val address: String,
    val name: String?,
    val lines: List<Line>,
    val isSure: Boolean = true,
    val hasNumber: Boolean = true,
    val person: Contact? = null,
    val listed: String? = null,
)

/** A conversation in Android's own store, and the newest text there from somebody else. */
internal data class Stored(val id: String, val address: String, val isGroup: Boolean, val heard: Line?)

/**
 * Which of the [stored] conversations [chat] is, whose notification has a contact and no number.
 * It is one only where the number there is that contact's and the newest text the same, and where
 * just one is like that: with a contact's two numbers, the text tells which.
 */
internal fun storedAs(chat: Chat, stored: List<Stored>, people: People): Stored? {
    val person = chat.person ?: return null
    val newest = chat.lines.filter(Line::incoming).maxByOrNull(Line::time) ?: return null
    return stored.filter { it.heard?.isStoredAs(newest) == true && !it.isGroup && person in people.of(it.address) }.singleOrNull()
}

/** Which conversation an answer goes to. */
internal sealed interface Target {
    /**
     * This one, whose notification has [key]. [stored] is its id in Android's own store, where
     * only [storedAs] says that it is this one.
     */
    data class One(val key: String, val chat: Chat, val stored: String? = null) : Target

    /** None whose notification is there now. */
    data object None : Target

    /** More than one goes by that name. */
    data object Several : Target

    /** Not the one the computer showed, or it did not say which that was where only that tells. */
    data object Changed : Target
}

/**
 * The texts the SMS app's notifications showed since this app started, for a phone without the
 * engine, and which conversation each notification is about now. They stay in memory: Android's
 * own store is the place for them.
 */
internal class Arrived {
    private val chats = HashMap<String, Chat>()

    /** What each notification shows now, by its key, the newest last. One can go from one conversation to another. */
    private val shown = LinkedHashMap<String, Chat>()
    private var others = 0

    /** Up to when the person has seen each conversation, by its id. */
    private val seen = HashMap<String, Long>()

    /** Every conversation, the newest first. */
    val all: List<Chat> @Synchronized get() = chats.values.sortedByDescending { it.lines.last().time }

    @Synchronized
    operator fun get(id: String): Chat? = chats[id]

    /** Takes in what the notification with [key] shows now, and returns what others wrote there and was not known. */
    @Synchronized
    fun take(key: String, now: Chat): List<Line> {
        val chat = now.copy(id = known(now) ?: "${now.id}#${++others}")
        shown.remove(key)
        shown[key] = chat
        val known = chats[chat.id]?.lines.orEmpty()
        val new = chat.lines.filter { line -> known.none { it.isSame(line) } }
        keep(chat.copy(lines = known + new))
        return new.filter(Line::incoming)
    }

    /** The notification with [key] is gone, or about something else. */
    @Synchronized
    fun gone(key: String) {
        shown.remove(key)
    }

    @Synchronized
    fun noneShown() = shown.clear()

    /** The conversation that the notification with [key] is about. */
    @Synchronized
    fun idOf(key: String): String? = shown[key]?.id

    /** The person has seen the conversation with [id] up to its text of [time]. Returns whether that is news. */
    @Synchronized
    fun saw(id: String, time: Long): Boolean {
        val before = waiting(id)
        seen[id] = maxOf(time, seen[id] ?: 0)
        return waiting(id) != before
    }

    /** How many texts there wait to be read: those since the person wrote, while their notification shows. */
    @Synchronized
    fun waiting(id: String): Int {
        if (shown.values.none { it.id == id }) return 0
        return chats[id]?.lines.orEmpty().takeLastWhile(Line::incoming).count { it.time > (seen[id] ?: 0) }
    }

    /**
     * The conversation an answer to [address] goes to. A text to the wrong person cannot be taken
     * back, so it is one only when nothing else shown now goes by that number or name. [thread] is
     * the id the computer showed: it has to be the same one, and only a number does without it. In
     * Android's own store a name is that of a sender without a number, and no contact's.
     */
    @Synchronized
    fun target(address: String, thread: String?, isSame: (String, String) -> Boolean): Target {
        val isStored = thread?.startsWith(ARRIVED) == false
        val matching = shown.entries.filter { (_, chat) ->
            val isListed = chat.id == thread && chat.listed != null && isSame(chat.listed, address)
            isListed || ((chat.hasNumber || !isStored) && (isSame(chat.address, address) || chat.name == address))
        }
        if (matching.distinctBy { it.value.id }.size > 1) return Target.Several
        val (key, chat) = matching.lastOrNull() ?: return Target.None
        if (thread != chat.id && (!chat.isSure || (thread != null && !isStored))) return Target.Changed
        return Target.One(key, chat)
    }

    /**
     * The conversations of Android's store that a notification without a number is about, by their
     * ids there. Two notifications for one of them say nothing.
     */
    @Synchronized
    fun targetsIn(stored: List<Stored>, people: People): Map<String, Target.One> = shown.entries
        .mapNotNull { (key, chat) -> storedAs(chat, stored, people)?.let { Target.One(key, chat, it.id) } }
        .groupBy { it.stored!! }.filterValues { it.size == 1 }.mapValues { it.value.single() }

    /** Whether a notification shown now names [name] and does not say which number of theirs, or which of that name, it is from. */
    @Synchronized
    fun isUnclear(name: String, settled: Collection<Target.One>): Boolean = shown.any { (key, chat) ->
        (chat.address == name || chat.person?.name == name) && settled.none { it.key == key }
    }

    /**
     * Whether [now], just read from the notification of [target], is still that conversation. Where
     * the text itself was what said so, it has to say it again, by the store as it is now. Where a
     * contact's number showed, it has to be theirs still.
     */
    @Synchronized
    fun isStill(target: Target.One, now: Chat, stored: List<Stored>, people: People): Boolean =
        known(now) == target.chat.id && now.address == target.chat.address &&
            (target.chat.listed == null || now.listed == target.chat.listed) &&
            (target.stored == null || storedAs(now, stored, people)?.id == target.stored)

    /** Adds [text], which this phone just sent to the conversation. */
    @Synchronized
    fun sent(id: String, text: String, time: Long) {
        val chat = chats[id] ?: return
        keep(chat.copy(lines = chat.lines + Line(text, time, incoming = false)))
    }

    /**
     * The id of the conversation that [now] is. Where only a title says it, that is the one whose
     * lines it goes on from: a notification of the same title with none of them may be someone else's.
     */
    private fun known(now: Chat): String? {
        if (now.isSure) return now.id
        return chats.values.firstOrNull { chat ->
            !chat.isSure && chat.id.substringBeforeLast('#') == now.id && now.lines.any { line -> chat.lines.any { it.isSame(line) } }
        }?.id
    }

    private fun keep(chat: Chat) {
        if (chat.lines.isEmpty()) return
        chats[chat.id] = chat.copy(lines = chat.lines.sortedBy(Line::time).takeLast(LINES_KEPT))
        if (chats.size > CHATS_KEPT) all.last().id.let { chats.remove(it); seen.remove(it) }
    }
}

/** A notification repeats the lines before the new one, and what was sent here with a time of its own. */
private fun Line.isSame(other: Line) = text == other.text && incoming == other.incoming &&
    (time == other.time || (!incoming && abs(time - other.time) < SAME_WITHIN_MS))

/** The same text from somebody else, here and in Android's store. */
private fun Line.isStoredAs(other: Line) = incoming && other.incoming && text.trim() == other.text.trim() && abs(time - other.time) <= STORED_WITHIN_MS
