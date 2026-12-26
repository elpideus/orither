package dev.orither.feature.access

import android.Manifest
import android.os.Build
import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** The things a computer can use on this phone, by the ids both sides know them by. */
@Serializable
enum class What {
    @SerialName("notifications") NOTIFICATIONS,
    @SerialName("messages") MESSAGES,
    @SerialName("calls") CALLS,
    @SerialName("contacts") CONTACTS,
    @SerialName("whatsapp") WHATSAPP,
    @SerialName("apps") APPS,
    @SerialName("app-windows") APP_WINDOWS,
    @SerialName("screen") SCREEN,
    @SerialName("touch") TOUCH,
    @SerialName("typing") TYPING,
    @SerialName("clipboard") CLIPBOARD,
    @SerialName("microphone") MICROPHONE,
    @SerialName("speaker") SPEAKER,
    @SerialName("camera") CAMERA,
    @SerialName("photos") PHOTOS,
    @SerialName("files") FILES,
    @SerialName("handoff") HANDOFF,

    /** Stays connected while Orither is closed. */
    @SerialName("background") BACKGROUND,

    /** The helper is back by itself after the phone restarts. The link always is, by [BACKGROUND]. */
    @SerialName("restarts") RESTARTS,
    ;

    val id: String get() = name.lowercase().replace('_', '-')

    companion object {
        fun of(id: String): What? = entries.firstOrNull { it.id == id }
    }
}

@Serializable
enum class State {
    /** Works now, with no question. */
    @SerialName("ready") READY,

    /** Works, and the phone asks the person each time. */
    @SerialName("asks") ASKS,

    /** Something has to be turned on first: [Item.missing]. */
    @SerialName("off") OFF,

    /** This phone cannot do it. */
    @SerialName("never") NEVER,
}

@Serializable
enum class By {
    /** The helper that adb starts. */
    @SerialName("engine") ENGINE,

    /** The app itself, with no debugging. */
    @SerialName("app") APP,
}

/** What can be missing, by the ids both sides know them by. A permission is [permission] and its Android name. */
object Need {
    const val ACCESSIBILITY = "accessibility"
    const val NOTIFICATION_ACCESS = "notification-access"
    const val BATTERY = "battery"
    const val AUTOSTART = "autostart"

    /** A Xiaomi phone's own switch for apps that open something while they are not on screen. */
    const val BACKGROUND_WINDOWS = "background-windows"

    /** Android asks before each time the screen is shown elsewhere, unless adb has allowed it for good. */
    const val PROJECT_MEDIA = "project-media"

    /** Android keeps notification access and accessibility from apps installed from a file until the person allows them. */
    const val RESTRICTED_SETTINGS = "restricted-settings"
    const val ALL_FILES = "all-files"

    /** The helper comes back after a restart only on a Wi-Fi where the person allowed Wireless debugging for good, and this is none. */
    const val NETWORK = "network"

    /** The same, and the phone is on no Wi-Fi at all. */
    const val WIFI = "wifi"

    /** The person turned Developer options off, and nothing starts the helper before they are on again. */
    const val DEVELOPER = "developer-options"

    /** The helper: only it can do this. */
    const val EXTENDED = "extended"

    /** This is the basic edition, which has not what this takes: see `Edition.kt`. */
    const val FULL_APP = "full-app"

    /** The person turned it off on the phone, and only they turn it on again: see [Switches]. */
    const val TURNED_OFF = "turned-off"

    private const val PERMISSION = "permission:"

    fun permission(name: String) = PERMISSION + name

    /** The permission that [need] names, if it names one. */
    fun permissionIn(need: String): String? = need.takeIf { it.startsWith(PERMISSION) }?.removePrefix(PERMISSION)
}

/** What falls short of a computer's use of something, though it works. */
object Limit {
    const val ASKS_EACH_TIME = "asks-each-time"
    const val STOPS_AT_LOCK = "stops-at-lock"

    /** Texts come from the SMS app's notifications, with none of those before. */
    const val NEW_ONLY = "new-only"

    /** What is copied on the phone goes to the computer by a tap there. */
    const val BY_TAP = "by-tap"

    /** The person chose single photos in Android's question, since 14. The rest is theirs to allow. */
    const val SOME_ONLY = "some-only"

    /** Android keeps the text of notifications with a sign-in code from other apps, since 15. Orither leaves it at that. */
    const val CODES_HIDDEN = "codes-hidden"

    /** Android blacks out an app that shows a password field, since 15, in a screen shared by an app. Orither leaves it at that. */
    const val PASSWORDS_HIDDEN = "passwords-hidden"
}

/** One thing a computer can use, and what is missing if it cannot. */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
data class Item(
    val id: What,
    val state: State,
    @EncodeDefault val by: By? = null,
    /** What to turn on, in order. Empty unless [state] is off. */
    @EncodeDefault val missing: List<String> = emptyList(),
    @EncodeDefault val limits: List<String> = emptyList(),
    /** The phone does not say whether the first of [missing] is on already. */
    @EncodeDefault(EncodeDefault.Mode.NEVER) val unsure: Boolean = false,
)

/** Everything at once, as computers get it. */
@Serializable
data class Working(val items: List<Item>, val engine: Boolean) {
    operator fun get(what: What): Item = items.first { it.id == what }

    /** The same where the person turned [off] as well. */
    fun without(off: Set<What>) = copy(items = items.map { if (it.id in off) turnedOff(it.id) else it })
}

/** Everything about the phone that decides what works on it, as read at one moment. */
internal data class Facts(
    val sdk: Int,
    /** Whether this is the full edition. */
    val full: Boolean,
    /** What the person turned off. */
    val turnedOff: Set<What>,
    /** Whether the engine runs. */
    val engine: Boolean,
    /** The runtime permissions Orither holds. */
    val held: Set<String>,
    /** Whether Android passes Orither the phone's notifications. */
    val listener: Boolean,
    /** Whether the accessibility service runs. */
    val accessibility: Boolean,
    /** Whether Android keeps notification access and accessibility from Orither, as from any app installed from a file. */
    val restricted: Boolean,
    val allFiles: Boolean,
    /** Whether the phone lets Orither run in the background however long it is unused. */
    val battery: Boolean,
    /** Whether Orither may start by itself, on phones with a switch for that. Null when the phone does not say. */
    val autostart: Boolean?,
    /** Whether Orither may open something while it is not on screen, as far as the phone's maker has a switch for it. Null when the phone does not say. */
    val backgroundWindows: Boolean?,
    /** Whether the screen may be shown elsewhere without Android's question. */
    val projectMedia: Boolean,
    /** The [Need] that keeps the engine from coming back after a restart, or null if it does. */
    val keptFrom: String?,
    val hasCamera: Boolean,
    val hasMicrophone: Boolean,
)

/** Each [Need] that is met, by its id: what a computer setting the phone up over a cable reads back after each step. */
internal fun Facts.granted(): List<String> = listOfNotNull(
    Need.ACCESSIBILITY.takeIf { accessibility },
    Need.NOTIFICATION_ACCESS.takeIf { listener },
    Need.ALL_FILES.takeIf { allFiles },
    Need.BATTERY.takeIf { battery },
    Need.AUTOSTART.takeIf { autostart == true },
    Need.BACKGROUND_WINDOWS.takeIf { backgroundWindows == true },
    Need.PROJECT_MEDIA.takeIf { projectMedia },
) + held.sorted().map(Need::permission)

/** What works on a phone that is as [facts] say. */
internal fun working(facts: Facts) = Working(What.entries.map { facts.item(it) }, facts.engine)

private fun Facts.item(what: What): Item =
    if (what in turnedOff) turnedOff(what) else possible(what)

private fun turnedOff(what: What) = Item(what, State.OFF, missing = listOf(Need.TURNED_OFF))

private fun Facts.possible(what: What): Item = when (what) {
    What.NOTIFICATIONS -> own(what, listening(), hiddenCodes())
    What.WHATSAPP -> own(what, listening())
    What.CALLS -> own(what, permissions(CALL_PERMISSIONS))
    What.CONTACTS -> own(what, permissions(listOf(Manifest.permission.READ_CONTACTS)))
    What.PHOTOS -> permissions(photoPermissions(sdk)).let { missing ->
        if (missing.isNotEmpty() && Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED in held) own(what, emptyList(), listOf(Limit.SOME_ONLY)) else own(what, missing)
    }
    What.FILES -> own(
        what,
        if (sdk >= Build.VERSION_CODES.R) listOfNotNull(Need.ALL_FILES.takeUnless { allFiles }) else permissions(FILE_PERMISSIONS),
    )
    What.SPEAKER -> own(what, emptyList())
    What.BACKGROUND -> own(what, listOfNotNull(Need.BATTERY.takeUnless { battery }) + starting())
    // Before Android 11 there is no Wireless debugging: the engine needs the cable after each restart.
    What.RESTARTS -> if (sdk < Build.VERSION_CODES.R) Item(what, State.NEVER) else own(what, starting() + listOfNotNull(keptFrom))
    What.CAMERA -> if (hasCamera) hardware(what, Manifest.permission.CAMERA) else Item(what, State.NEVER)
    What.MICROPHONE -> if (hasMicrophone) hardware(what, Manifest.permission.RECORD_AUDIO) else Item(what, State.NEVER)
    What.SCREEN -> if (engine) engineOnly(what) else screen()
    What.TOUCH, What.TYPING -> if (engine) engineOnly(what) else own(what, control())
    What.APPS -> if (engine) engineOnly(what) else own(what, control() + listOfNotNull(Need.BACKGROUND_WINDOWS.takeIf { backgroundWindows == false }))
    // Android keeps the store of texts from the app, and what others copy unless it is on the screen.
    What.MESSAGES -> if (engine) engineOnly(what) else own(what, listening(), listOf(Limit.NEW_ONLY) + hiddenCodes())
    What.CLIPBOARD -> if (engine) engineOnly(what) else own(what, emptyList(), listOf(Limit.BY_TAP))
    What.APP_WINDOWS, What.HANDOFF -> engineOnly(what)
}

/** Something the app does itself, whether or not the engine runs, once nothing is [missing]. */
private fun Facts.own(what: What, missing: List<String>, limits: List<String> = emptyList()) = Item(
    what,
    if (missing.isEmpty()) State.READY else State.OFF,
    By.APP.takeIf { missing.isEmpty() },
    missing,
    limits.takeIf { missing.isEmpty() }.orEmpty(),
    unsure = missing.firstOrNull() == Need.AUTOSTART && autostart == null,
)

/** Android asks before the app may show the screen. Without a word it goes only if adb allowed it, and Orither may open the question. */
private fun Facts.screen(): Item {
    val hidden = Limit.PASSWORDS_HIDDEN.takeIf { sdk >= Build.VERSION_CODES.VANILLA_ICE_CREAM }
    if (projectMedia && accessibility) return Item(What.SCREEN, State.READY, By.APP, limits = listOfNotNull(hidden))
    val limits = listOfNotNull(
        Limit.ASKS_EACH_TIME,
        Limit.STOPS_AT_LOCK.takeIf { sdk >= Build.VERSION_CODES.VANILLA_ICE_CREAM && !projectMedia },
        hidden,
    )
    return Item(What.SCREEN, State.ASKS, By.APP, limits = limits)
}

private fun Facts.control() = if (accessibility) emptyList() else unlocked(Need.ACCESSIBILITY)

/** Since Android 11 an app gets these from the background only with its accessibility service on. */
private fun Facts.hardware(what: What, permission: String): Item = when {
    engine -> engineOnly(what)
    sdk < Build.VERSION_CODES.R -> own(what, permissions(listOf(permission)))
    else -> own(what, permissions(listOf(permission)) + control())
}

private fun Facts.engineOnly(what: What) =
    if (engine) Item(what, State.READY, By.ENGINE) else Item(what, State.OFF, missing = listOf(Need.EXTENDED))

private fun Facts.listening() = if (listener) emptyList() else unlocked(Need.NOTIFICATION_ACCESS)

/** [need], one of the services only the full edition has, after what keeps the person from turning it on. */
private fun Facts.unlocked(need: String) =
    if (full) listOfNotNull(Need.RESTRICTED_SETTINGS.takeIf { restricted }, need) else listOf(Need.FULL_APP)

private fun Facts.permissions(names: List<String>) = names.filterNot { it in held }.map(Need::permission)

private fun Facts.hiddenCodes() = listOfNotNull(Limit.CODES_HIDDEN.takeIf { sdk >= Build.VERSION_CODES.VANILLA_ICE_CREAM })

private fun Facts.starting() = listOfNotNull(Need.AUTOSTART.takeUnless { autostart == true })

internal val CALL_PERMISSIONS = listOf(
    Manifest.permission.READ_PHONE_STATE,
    Manifest.permission.READ_CALL_LOG,
    Manifest.permission.ANSWER_PHONE_CALLS,
    Manifest.permission.CALL_PHONE,
    Manifest.permission.READ_CONTACTS,
)

/** Before Android 11 there is no access to all files, and the storage permission still reaches them. */
internal val FILE_PERMISSIONS = listOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE)

/** The gallery's permission, which Android 13 split by kind. */
internal fun photoPermissions(sdk: Int): List<String> = if (sdk >= Build.VERSION_CODES.TIRAMISU) {
    listOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
} else {
    listOf(Manifest.permission.READ_EXTERNAL_STORAGE)
}
