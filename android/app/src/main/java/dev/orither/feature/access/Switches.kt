package dev.orither.feature.access

import android.content.SharedPreferences
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

private const val OFF = "off"
private const val KEPT_FROM = "clipboard-kept-from"

/** What `calls` says of the contacts, whose switch is another than the calls'. */
private val CONTACTS = setOf("contacts", "contact-picture", "contacts-changed")

/** What the computer is told when it asks for something the person turned off. */
class TurnedOff : Exception("Turned off on the phone")

/**
 * What the person turned off for every computer, since Android lets no app hand a permission back,
 * and the computers they keep the clipboard from, the one thing they choose for each.
 * Only the phone's own screens may turn a thing on again: no computer, no setup over a cable and no
 * update does. Kept in the app's private files, so it outlives updates and restarts.
 */
internal class Switches(private val memory: SharedPreferences) {
    private val current = MutableStateFlow(memory.getStringSet(OFF, null).orEmpty().mapNotNullTo(HashSet<What>(), What::of).toSet())

    /** The things turned off. */
    val off: StateFlow<Set<What>> = current

    private val keptFrom = MutableStateFlow(memory.getStringSet(KEPT_FROM, null).orEmpty().toSet())

    /** The computers that do not get the clipboard, though others may. */
    val clipboardKeptFrom: StateFlow<Set<String>> = keptFrom

    fun isOn(what: What): Boolean = what !in off.value

    fun set(what: What, on: Boolean) {
        current.value = if (on) current.value - what else current.value + what
        memory.edit { putStringSet(OFF, current.value.mapTo(HashSet()) { it.id }) }
    }

    /** Shares the clipboard with [computer], as with any new one, or keeps it from it. */
    fun shareClipboard(computer: String, on: Boolean) {
        keptFrom.value = if (on) keptFrom.value - computer else keptFrom.value + computer
        memory.edit { putStringSet(KEPT_FROM, keptFrom.value) }
    }

    /** What [computer] cannot have, because the person says so. */
    fun offFor(computer: String): Set<What> = if (computer in keptFrom.value) off.value + What.CLIPBOARD else off.value

    /** Whether the person lets [computer] have what [feature]'s [method] uses. */
    fun allows(computer: String, feature: String, method: String, body: JsonElement): Boolean {
        val used = uses(feature, method, body)
        return used.isEmpty() || !offFor(computer).containsAll(used)
    }

    /** Throws [TurnedOff] unless [allows]. */
    fun check(computer: String, feature: String, method: String, body: JsonElement) {
        if (!allows(computer, feature, method, body)) throw TurnedOff()
    }
}

/**
 * The things that a call, notice or stream serves, in either direction. It is refused once the
 * person turned all of them off. Empty for what the link itself needs, and for what goes on inside
 * a capture, which [Switches] let start: turning its thing off ends it.
 */
internal fun uses(feature: String, method: String, body: JsonElement): Set<What> = when (feature) {
    "notifications" -> setOf(What.NOTIFICATIONS)
    "sms" -> setOf(What.MESSAGES)
    "calls" -> setOf(if (method in CONTACTS) What.CONTACTS else What.CALLS)
    "whatsapp" -> setOf(What.WHATSAPP)
    "gallery" -> setOf(What.PHOTOS)
    "files" -> setOf(What.FILES)
    "clipboard" -> setOf(What.CLIPBOARD)
    "speaker" -> setOf(What.SPEAKER)
    "apps" -> when (method) {
        "open" -> setOf(What.APPS)
        "icon" -> setOf(What.APPS, What.APP_WINDOWS, What.NOTIFICATIONS)
        else -> setOf(What.APPS, What.APP_WINDOWS)
    }
    "screen" -> when (method) {
        "start" -> sources(body)
        "foreground", "handoff" -> setOf(What.HANDOFF)
        else -> emptySet()
    }
    else -> emptySet()
}

/** The one thing that a capture with these options is of. Its switch, its Stop and its notice go by that. */
internal fun captured(body: JsonElement): What = sources(body).singleOrNull() ?: error("A capture is of one thing")

/** All that a capture with these options shows or plays, as scrcpy reads them: the last word counts, and picture and sound are on. */
private fun sources(body: JsonElement): Set<What> {
    val options = body.jsonObject["options"]?.jsonArray.orEmpty().mapNotNull { it.jsonPrimitive.contentOrNull }
    fun said(name: String) = options.lastOrNull { it.startsWith("$name=") }?.substringAfter('=')
    fun isOn(name: String) = said(name)?.toBoolean() ?: true
    val seen = when {
        !isOn("video") -> null
        said("video_source") == "camera" -> What.CAMERA
        said("new_display") != null -> What.APP_WINDOWS
        else -> What.SCREEN
    }
    val heard = when {
        !isOn("audio") -> null
        said("audio_source") in OWN_SOUND -> What.SCREEN
        else -> What.MICROPHONE
    }
    return setOfNotNull(seen, heard)
}

/** What scrcpy calls the sound that the phone plays, which goes with its screen. Its other sources all hear the person. */
private val OWN_SOUND = setOf(null, "output", "playback")
