package dev.orither.feature.sms

import android.app.Notification
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.content.res.Resources
import android.os.Bundle
import android.service.notification.StatusBarNotification
import android.telephony.PhoneNumberUtils
import androidx.core.app.NotificationCompat

private val MARKS = Regex("[\\u200E\\u200F\\u202A-\\u202E\\u2066-\\u2069]")
private val NUMBER = Regex("\\+?[\\d\\s().\\-/*#]{3,}")

/** Who wrote a line, as a notification has it. */
internal data class Writer(val name: String?, val uri: String?)

/** What a notification of the SMS app says of its conversation. */
internal data class Told(
    val key: String,
    val shortcut: String?,
    val title: String,
    /** The app calls it a group, or gives it a title of its own. */
    val isGroup: Boolean,
    val writers: List<Writer>,
    val lines: List<Line>,
)

/** The conversation that the SMS app's notification [posted] is about, or null when it is about something else. */
internal fun chatIn(posted: StatusBarNotification, people: People): Chat? =
    told(posted)?.let { chatOf(it, PhoneNumberUtils::normalizeNumber, people, hidden()) }

/** The newest text from somebody else in [posted], or only when it came where Android hides its words. */
internal fun newestIn(posted: StatusBarNotification, people: People): Newest? {
    chatIn(posted, people)?.let { return it.newest() }
    val lines = told(posted)?.lines.orEmpty()
    return if (lines.isNotEmpty() && lines.all { it.text == hidden() }) Newest(null, posted.postTime, null) else null
}

/** What Android puts in place of a text that it hides from Orither, as one with a sign-in code, from Android 15. */
private fun hidden(): String? = Resources.getSystem().run {
    @Suppress("DiscouragedApi") // Android has no public name for it.
    getIdentifier("redacted_notification_message", "string", "android").takeIf { it != 0 }?.let(::getString)
}

private fun told(posted: StatusBarNotification): Told? {
    val notification = posted.notification
    if (notification.flags and Notification.FLAG_GROUP_SUMMARY != 0) return null
    val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(notification)
    val title = (style?.conversationTitle ?: notification.extras.getCharSequence(Notification.EXTRA_TITLE)).plain()
    val lines = when {
        style != null -> style.messages.mapNotNull { message ->
            message.text?.let { Line(it.toString(), message.timestamp, incoming = message.person != null) }
        }
        notification.category == Notification.CATEGORY_MESSAGE -> {
            val text = notification.extras.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: notification.extras.getCharSequence(Notification.EXTRA_TEXT)
            listOfNotNull(text?.let { Line(it.toString(), notification.`when`.takeIf { at -> at > 0 } ?: posted.postTime, incoming = true) })
        }
        else -> emptyList()
    }
    val writers = style?.messages.orEmpty().mapNotNull { it.person }.map { Writer(it.name?.plain(), it.uri) }.distinct()
    val titled = style?.conversationTitle != null && writers.any { it.name != title }
    return Told(posted.key, notification.shortcutId, title, style?.isGroupConversation == true || titled, writers, lines)
}

/**
 * The conversation in [told]. Only a conversation with one other person goes by a number: a group
 * is not one of its members, whether or not the app says that it is a group. Android's own words
 * in place of a [hidden] text are nobody's, and there is no conversation in them.
 */
internal fun chatOf(told: Told, normalized: (String) -> String, people: People, hidden: String? = null): Chat? {
    val lines = told.lines.filter { it.text != hidden }
    if (told.title.isBlank() || lines.isEmpty()) return null
    val isGroup = told.isGroup || told.writers.size > 1
    val titleIsNumber = NUMBER.matches(told.title)
    val number = when {
        isGroup -> null
        else -> told.writers.firstNotNullOfOrNull { it.uri?.takeIf { uri -> uri.startsWith("tel:") } }?.removePrefix("tel:") ?: told.title.takeIf { titleIsNumber }
    }
    val name = if (titleIsNumber) number?.let { people.of(it).firstOrNull()?.name } else told.title.takeIf { number != null }
    // A title alone may be another's too, and the notification may go on to another conversation.
    val own = told.shortcut ?: number?.let(normalized) ?: "${told.title}|${told.key}"
    val person = if (number == null) personIn(told, people) else null
    // Whoever texts can call themselves by a contact's name. The app's link to the contact comes from their number.
    val listed = person?.takeIf { told.writers.any { it.uri != null } }?.let(people::numbers)?.distinctBy(normalized)?.singleOrNull()
    return Chat(ARRIVED + own, number ?: told.title, name, lines, told.shortcut != null || number != null, number != null, person, listed)
}

/** Marks that keep a number left to right are not part of it. */
private fun CharSequence?.plain() = this?.toString().orEmpty().replace(MARKS, "").trim()

/** The notification's own way to answer, if it has one. */
internal fun wayIn(posted: StatusBarNotification): Way? =
    posted.notification.actions?.firstOrNull { action -> action.remoteInputs?.any(RemoteInput::getAllowFreeFormInput) == true }
        ?.let { Way(it.actionIntent, it.remoteInputs) }

/** The notification's own way to mark its conversation as read, which some apps offer to cars and watches only. */
internal fun markReadIn(posted: StatusBarNotification): PendingIntent? {
    val shown = posted.notification.actions.orEmpty().firstOrNull { it.semanticAction == Notification.Action.SEMANTIC_ACTION_MARK_AS_READ }
    return shown?.actionIntent ?: NotificationCompat.getInvisibleActions(posted.notification)
        .firstOrNull { it.semanticAction == NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ }?.actionIntent
}

/** How a notification is answered: what it [sends], with the text in its [fields]. The same [sends] leads to one conversation at a time. */
internal class Way(private val sends: PendingIntent, private val fields: Array<RemoteInput>) {
    /** Answers with [text], as typing in the notification does: the SMS app sends it. */
    fun reply(context: Context, text: String) {
        val answer = Bundle()
        fields.filter(RemoteInput::getAllowFreeFormInput).forEach { answer.putCharSequence(it.resultKey, text) }
        val intent = Intent().addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
        RemoteInput.addResultsToIntent(fields, intent, answer)
        RemoteInput.setResultsSource(intent, RemoteInput.SOURCE_FREE_FORM_INPUT)
        sends.send(context, 0, intent)
    }

    override fun equals(other: Any?) = other is Way && other.sends == sends

    override fun hashCode() = sends.hashCode()
}
