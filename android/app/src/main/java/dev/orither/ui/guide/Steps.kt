package dev.orither.ui.guide

import android.Manifest
import dev.orither.feature.access.Item
import dev.orither.feature.access.Need
import dev.orither.ui.Alone
import dev.orither.ui.Memory
import dev.orither.ui.Thing
import dev.orither.ui.needs
import dev.orither.ui.wantCable

/** Orither's own notices, and Bluetooth for its link: what the phone does not count among what a computer uses. */
internal val NOTICES = Need.permission(Manifest.permission.POST_NOTIFICATIONS)
internal val BLUETOOTH = Need.permission(Manifest.permission.BLUETOOTH_CONNECT)

/** What the person set aside when they said no to the cable. Not a need of the phone's. */
internal const val CABLE = "cable"

/**
 * Whether plugging the phone in once is the shortest way to what is left: for whatever only a cable
 * turns on, and instead of several steps by hand. Not once a computer has set the phone up that way.
 */
internal fun List<Item>.cableLeads(alone: Alone, memory: Memory): Boolean =
    !memory.cabled && CABLE !in memory.skipped && (wantCable(alone).isNotEmpty() || stepsFor(left() - memory.skipped).size > 1)

/** One screen of the guide: one thing to do, whatever it takes on this phone. In the order they are shown. */
internal enum class Step {
    /** Accessibility: the one switch that lets a computer touch, type and open things here, so it comes first. */
    CONTROL,

    /** The app may stay awake, show its own notices and use Bluetooth: short questions of Android's, under one tap. */
    AWAKE,
    AUTOSTART,
    NOTIFICATIONS,

    /** Android's own questions, one after the other. */
    PERMISSIONS,
    FILES,

    /** Wireless debugging, for good on the Wi-Fi the phone is on: the helper starts over it after a restart. */
    NETWORK,

    /** Developer options, which the person turned off: the helper cannot start without them. */
    DEVELOPER,

    /** Opening things while another app is in front, on phones that keep a switch for it. */
    POPUPS,

    /** Nothing to do here: what is missing is in the other copy of the app. */
    FULL_APP,
    ;

    fun isFor(need: String): Boolean = when (this) {
        AWAKE -> need == Need.BATTERY || need == NOTICES || need == BLUETOOTH
        AUTOSTART -> need == Need.AUTOSTART
        NOTIFICATIONS -> need == Need.NOTIFICATION_ACCESS
        CONTROL -> need == Need.ACCESSIBILITY
        PERMISSIONS -> need != NOTICES && need != BLUETOOTH && Need.permissionIn(need) != null
        FILES -> need == Need.ALL_FILES
        NETWORK -> need == Need.NETWORK
        DEVELOPER -> need == Need.DEVELOPER
        POPUPS -> need == Need.BACKGROUND_WINDOWS
        FULL_APP -> need == Need.FULL_APP
    }
}

/** What is left to do, in the guide's order. */
internal fun stepsFor(needs: Collection<String>): List<Step> = Step.entries.filter { step -> needs.any(step::isFor) }

/**
 * What the guide leads through for [thing], or for everything when it is null. [own] is what Orither lacks for
 * itself, which is the business of staying connected: no computer uses it.
 */
internal fun List<Item>.toDo(thing: Thing?, own: List<String>): List<String> =
    (thing?.let(::needs) ?: left()) + own.takeIf { thing == null || thing == Thing.CONNECTED }.orEmpty()

/**
 * Everything a computer could use that the person can still turn on, for the guide after linking.
 * Not the Wi-Fi: that would come up again on every network, and most are none to trust. Nor
 * Developer options, which the person turned off themselves: Home says so while they are.
 */
internal fun List<Item>.left(): List<String> =
    Thing.entries.flatMap { needs(it) }.distinct() - setOf(Need.NETWORK, Need.DEVELOPER) + listOfNotNull(Need.FULL_APP.takeIf { any { Need.FULL_APP in it.missing } })
