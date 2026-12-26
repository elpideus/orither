package dev.orither.ui

import android.os.Build
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import dev.orither.R
import dev.orither.feature.access.Item
import dev.orither.feature.access.Limit
import dev.orither.feature.access.Need
import dev.orither.feature.access.State
import dev.orither.feature.access.What
import dev.orither.feature.access.photoPermissions

/**
 * What a computer can use, as people think of it: some of these are several of the phone's own ids,
 * which are turned on and off together. The first id is the one that matters most.
 */
internal enum class Thing(
    val whats: List<What>,
    @param:StringRes val title: Int,
    @param:StringRes val about: Int,
    @param:DrawableRes val icon: Int,
) {
    NOTIFICATIONS(listOf(What.NOTIFICATIONS, What.WHATSAPP), R.string.thing_notifications, R.string.thing_notifications_about, R.drawable.ic_bell),
    MESSAGES(listOf(What.MESSAGES), R.string.thing_messages, R.string.thing_messages_about, R.drawable.ic_message),
    CALLS(listOf(What.CALLS, What.CONTACTS), R.string.thing_calls, R.string.thing_calls_about, R.drawable.ic_phone),
    PHOTOS(listOf(What.PHOTOS), R.string.thing_photos, R.string.thing_photos_about, R.drawable.ic_image),
    FILES(listOf(What.FILES), R.string.thing_files, R.string.thing_files_about, R.drawable.ic_folder),
    SCREEN(listOf(What.SCREEN), R.string.thing_screen, R.string.thing_screen_about, R.drawable.ic_screen),
    CONTROL(listOf(What.TOUCH, What.TYPING), R.string.thing_control, R.string.thing_control_about, R.drawable.ic_pointer),
    APPS(listOf(What.APPS, What.APP_WINDOWS, What.HANDOFF), R.string.thing_apps, R.string.thing_apps_about, R.drawable.ic_open_out),
    CLIPBOARD(listOf(What.CLIPBOARD), R.string.thing_clipboard, R.string.thing_clipboard_about, R.drawable.ic_clipboard),
    MICROPHONE(listOf(What.MICROPHONE), R.string.thing_microphone, R.string.thing_microphone_about, R.drawable.ic_microphone),
    CAMERA(listOf(What.CAMERA), R.string.thing_camera, R.string.thing_camera_about, R.drawable.ic_camera),
    SPEAKER(listOf(What.SPEAKER), R.string.thing_speaker, R.string.thing_speaker_about, R.drawable.ic_speaker),
    CONNECTED(listOf(What.BACKGROUND, What.RESTARTS), R.string.thing_connected, R.string.thing_connected_about, R.drawable.ic_wifi),
    ;

    /** Staying connected is not something a computer uses, so there is nothing to refuse it. */
    val switchable: Boolean get() = this != CONNECTED

    companion object {
        /** The thing that [id], one of the phone's own ids, belongs to. */
        fun of(id: String): Thing? = entries.firstOrNull { thing -> thing.whats.any { it.id == id } }

        val seen = listOf(NOTIFICATIONS, MESSAGES, CALLS, PHOTOS, FILES)
        val used = listOf(SCREEN, CONTROL, APPS, CLIPBOARD, MICROPHONE, CAMERA, SPEAKER)
    }
}

/** How things stand with a [Thing]. */
internal enum class Standing(@param:StringRes val word: Int) {
    ON(R.string.standing_on),
    ASKS(R.string.standing_asks),

    /** It works, but not all of it: more would with something the person can turn on, or with the helper. */
    PARTLY(R.string.standing_partly),

    /** Something is missing that the person can turn on here, now. */
    OFF(R.string.standing_off),

    /** The person turned it off in Orither. */
    TURNED_OFF(R.string.standing_off),

    /** This copy of the app is the one for downloads, which does not have it. */
    FULL_APP(R.string.standing_cable),
    NEVER(R.string.standing_never),
    ;

    val works: Boolean get() = this == ON || this == ASKS || this == PARTLY

    /** Whether a switch on this phone changes it. */
    val switches: Boolean get() = works || this == OFF || this == TURNED_OFF
}

/** What starts the helper, where that is not for the person to turn on here, in a line. */
internal enum class Starter(@param:StringRes val words: Int, @param:DrawableRes val icon: Int) {
    CABLE(R.string.starts_by_cable, R.drawable.ic_cable),
    WIFI(R.string.starts_on_wifi, R.drawable.ic_wifi),
    COMPUTER(R.string.starts_with_computer, R.drawable.ic_computer),
}

/** What cannot be put right with a tap on this phone. */
private val beyond = setOf(Need.EXTENDED, Need.FULL_APP, Need.TURNED_OFF)

/** What falls short only for as long as the helper does not run. */
private val withoutHelper = setOf(Limit.NEW_ONLY, Limit.BY_TAP)

/** Asked for again, Android offers all of them. */
private val allPhotos = photoPermissions(Build.VERSION_CODES.UPSIDE_DOWN_CAKE).map(Need::permission)

private fun List<Item>.of(thing: Thing) = filter { it.id in thing.whats && it.state != State.NEVER }

internal fun List<Item>.standing(thing: Thing): Standing {
    val items = of(thing)
    val main = items.firstOrNull { it.id == thing.whats.first() } ?: items.firstOrNull() ?: return Standing.NEVER
    return when {
        items.any { Need.TURNED_OFF in it.missing } -> Standing.TURNED_OFF
        Need.FULL_APP in main.missing -> Standing.FULL_APP
        main.state == State.OFF -> Standing.OFF
        needs(thing).isNotEmpty() || wantsHelper(thing) || thing == Thing.CONNECTED && restartsByCable() -> Standing.PARTLY
        main.state == State.ASKS -> Standing.ASKS
        else -> Standing.ON
    }
}

/** Whether the helper needs the cable after each restart: the phone did not let Orither start it, or has no way to. The link comes back all the same. */
internal fun List<Item>.restartsByCable(): Boolean = any { it.id == What.RESTARTS && (it.state == State.NEVER || Need.EXTENDED in it.missing) }

/** Whether something of [thing] waits for the helper, or is its coming back. */
internal fun List<Item>.wantsHelper(thing: Thing): Boolean =
    of(thing).any { Need.EXTENDED in it.missing || Need.DEVELOPER in it.missing || it.limits.any(withoutHelper::contains) }

/** What the person can still turn on for [thing], in order. Being on no Wi-Fi passes by itself. */
internal fun List<Item>.needs(thing: Thing): List<String> =
    of(thing).filter { it.missing.none(beyond::contains) }.flatMap { if (Limit.SOME_ONLY in it.limits) allPhotos else it.missing }.distinct() - Need.WIFI

/** The things that [needs] would turn on. */
internal fun List<Item>.lacking(needs: Collection<String>): List<Thing> = Thing.entries.filter { thing -> needs(thing).any(needs::contains) }

/** Whether the helper waits for nothing but the person's word that it may start on the Wi-Fi the phone is on. */
internal fun List<Item>.waitsForWifi(alone: Alone): Boolean = !alone.running && any { Need.NETWORK in it.missing }

/** What starts the helper, while a thing waits for it. Null also where the person has something to do first, which has words of its own. */
internal fun List<Item>.starter(alone: Alone): Starter? = when {
    alone.running || alone.lacksDeveloper || waitsForWifi(alone) || Thing.entries.none { it.switchable && wantsHelper(it) } -> null
    !alone.comesBack -> Starter.CABLE
    any { Need.WIFI in it.missing } -> Starter.WIFI
    else -> Starter.COMPUTER
}

internal fun isForCable(need: String) = need == Need.EXTENDED || need == Need.FULL_APP

/** What only a cable turns on. */
internal fun List<Item>.wantCable(alone: Alone): List<Thing> = starter(alone).let { starter ->
    Thing.entries.filter { standing(it) == Standing.FULL_APP || starter == Starter.CABLE && it.switchable && wantsHelper(it) }
}

/** The known shortfalls of the way [thing] works now, in words. */
@StringRes
internal fun limitWords(limit: String): Int? = when (limit) {
    "asks-each-time" -> R.string.limit_asks
    "stops-at-lock" -> R.string.limit_lock
    "new-only" -> R.string.limit_new_only
    "by-tap" -> R.string.limit_by_tap
    "some-only" -> R.string.limit_some_only
    "phone-screen" -> R.string.limit_phone_screen
    "no-sound" -> R.string.limit_no_sound
    "codes-hidden" -> R.string.limit_codes
    "passwords-hidden" -> R.string.limit_passwords
    else -> null
}

internal fun List<Item>.limits(thing: Thing): List<String> = of(thing).flatMap { it.limits }.distinct()
