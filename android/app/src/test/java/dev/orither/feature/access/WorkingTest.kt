package dev.orither.feature.access

import dev.orither.feature.body
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject

class WorkingTest {
    /** A phone just linked by a code: nothing allowed, no engine. */
    private val fresh = Facts(
        sdk = 36,
        full = true,
        turnedOff = emptySet(),
        engine = false,
        held = emptySet(),
        listener = false,
        accessibility = false,
        restricted = false,
        allFiles = false,
        battery = false,
        autostart = true,
        backgroundWindows = true,
        projectMedia = false,
        keptFrom = null,
        hasCamera = true,
        hasMicrophone = true,
    )

    @Test
    fun aFreshPhoneSaysWhatEachThingNeeds() {
        val now = working(fresh)
        assertEquals(Item(What.NOTIFICATIONS, State.OFF, missing = listOf("notification-access")), now[What.NOTIFICATIONS])
        assertEquals(listOf("permission:android.permission.READ_CONTACTS"), now[What.CONTACTS].missing)
        assertEquals(listOf("all-files"), now[What.FILES].missing)
        assertEquals(listOf("battery"), now[What.BACKGROUND].missing)
        assertEquals(State.READY, now[What.SPEAKER].state)
        assertEquals(What.entries.size, now.items.size)
        assertTrue(now.items.all { (it.state == State.OFF) == it.missing.isNotEmpty() })
    }

    @Test
    fun aPhoneInstalledFromAFileFirstNeedsTheRestrictionLifted() {
        assertEquals(listOf("restricted-settings", "notification-access"), working(fresh.copy(restricted = true))[What.WHATSAPP].missing)
        assertEquals(State.READY, working(fresh.copy(restricted = true, listener = true))[What.WHATSAPP].state)
    }

    @Test
    fun theBasicEditionSaysThatItLacksTheListener() {
        val basic = working(fresh.copy(full = false, restricted = true))
        assertEquals(listOf("full-app"), basic[What.NOTIFICATIONS].missing)
        assertEquals(listOf("full-app"), basic[What.WHATSAPP].missing)
    }

    @Test
    fun whatThePersonTurnedOffSaysOnlyThat() {
        for (what in What.entries) {
            for (engine in listOf(false, true)) {
                val item = working(fresh.copy(engine = engine, turnedOff = setOf(what)))[what]
                assertEquals(Item(what, State.OFF, missing = listOf("turned-off")), item)
            }
        }
    }

    @Test
    fun theEngineDoesWhatOnlyItCan() {
        assertEquals(Item(What.SCREEN, State.READY, By.ENGINE), working(fresh.copy(engine = true))[What.SCREEN])
        assertEquals(listOf("extended"), working(fresh)[What.APP_WINDOWS].missing)
    }

    @Test
    fun withoutTheEngineTextsAreTheNewOnesAndTheClipboardGoesByTap() {
        assertEquals(listOf("notification-access"), working(fresh)[What.MESSAGES].missing)
        val listening = fresh.copy(listener = true)
        assertEquals(Item(What.MESSAGES, State.READY, By.APP, limits = listOf("new-only", "codes-hidden")), working(listening)[What.MESSAGES])
        assertEquals(listOf("new-only"), working(listening.copy(sdk = 34))[What.MESSAGES].limits)
        assertEquals(Item(What.MESSAGES, State.READY, By.ENGINE), working(listening.copy(engine = true))[What.MESSAGES])
        assertEquals(Item(What.CLIPBOARD, State.READY, By.APP, limits = listOf("by-tap")), working(fresh)[What.CLIPBOARD])
    }

    @Test
    fun withoutTheEngineAppsOpenWhereAndroidLetsOritherOpenThings() {
        assertEquals(listOf("accessibility"), working(fresh)[What.APPS].missing)
        val allowed = fresh.copy(accessibility = true)
        assertEquals(Item(What.APPS, State.READY, By.APP), working(allowed)[What.APPS])
        assertEquals(listOf("background-windows"), working(allowed.copy(backgroundWindows = false))[What.APPS].missing)
        // Most phones have no such switch, or do not say.
        assertEquals(State.READY, working(allowed.copy(backgroundWindows = null))[What.APPS].state)
    }

    @Test
    fun withoutTheEngineTheMicrophoneAndTheCameraTakeTheirPermissionAndAccessibility() {
        val microphone = "android.permission.RECORD_AUDIO"
        assertEquals(listOf("permission:$microphone", "accessibility"), working(fresh)[What.MICROPHONE].missing)
        val allowed = fresh.copy(held = setOf(microphone), accessibility = true)
        assertEquals(Item(What.MICROPHONE, State.READY, By.APP), working(allowed)[What.MICROPHONE])
        assertEquals(listOf("permission:android.permission.CAMERA"), working(allowed)[What.CAMERA].missing)
        // Before Android 11 an app needs no more than the permission.
        assertEquals(State.READY, working(allowed.copy(sdk = 29, accessibility = false))[What.MICROPHONE].state)
        assertEquals(State.NEVER, working(allowed.copy(hasCamera = false))[What.CAMERA].state)
        assertEquals(Item(What.CAMERA, State.READY, By.ENGINE), working(fresh.copy(engine = true))[What.CAMERA])
    }

    @Test
    fun withoutTheEngineTheScreenAsksAndTouchNeedsAccessibility() {
        assertEquals(
            Item(What.SCREEN, State.ASKS, By.APP, limits = listOf("asks-each-time", "stops-at-lock", "passwords-hidden")),
            working(fresh)[What.SCREEN],
        )
        assertEquals(listOf("asks-each-time"), working(fresh.copy(sdk = 29))[What.SCREEN].limits)
        assertEquals(listOf("accessibility"), working(fresh)[What.TOUCH].missing)
        assertEquals(listOf("restricted-settings", "accessibility"), working(fresh.copy(restricted = true))[What.TYPING].missing)
        assertEquals(listOf("full-app"), working(fresh.copy(full = false))[What.TOUCH].missing)
        val setUp = working(fresh.copy(accessibility = true, projectMedia = true))
        assertEquals(Item(What.SCREEN, State.READY, By.APP, limits = listOf("passwords-hidden")), setUp[What.SCREEN])
        assertEquals(Item(What.TOUCH, State.READY, By.APP), setUp[What.TOUCH])
        // Orither cannot open Android's question by itself, though Android would not ask it.
        assertEquals(State.ASKS, working(fresh.copy(projectMedia = true))[What.SCREEN].state)
    }

    @Test
    fun signInCodesStayHiddenSinceAndroid15() {
        assertEquals(listOf("codes-hidden"), working(fresh.copy(listener = true))[What.NOTIFICATIONS].limits)
        assertEquals(emptyList(), working(fresh.copy(listener = true, sdk = 34))[What.NOTIFICATIONS].limits)
        assertEquals(emptyList(), working(fresh)[What.NOTIFICATIONS].limits)
    }

    @Test
    fun whatIsGrantedGoesByTheSameNamesAsWhatIsMissing() {
        assertEquals(listOf("autostart", "background-windows"), fresh.granted())
        val setUp = fresh.copy(
            held = setOf("android.permission.READ_CONTACTS"),
            listener = true,
            accessibility = true,
            allFiles = true,
            battery = true,
            autostart = null,
            backgroundWindows = null,
            projectMedia = true,
        )
        assertEquals(
            listOf(
                "accessibility",
                "notification-access",
                "all-files",
                "battery",
                "project-media",
                "permission:android.permission.READ_CONTACTS",
            ),
            setUp.granted(),
        )
    }

    @Test
    fun makersWithAnAutostartSwitchAreKnownInAnyCase() {
        assertEquals(Maker.XIAOMI, Maker.of("Xiaomi"))
        assertEquals(Maker.HUAWEI, Maker.of("HUAWEI"))
        assertEquals(Maker.VIVO, Maker.of("vivo"))
        assertEquals(null, Maker.of("Google"))
    }

    @Test
    fun aPhoneThatHidesItsAutostartSwitchIsUnsureOfIt() {
        val hidden = working(fresh.copy(battery = true, autostart = null))
        assertEquals(Item(What.RESTARTS, State.OFF, missing = listOf("autostart"), unsure = true), hidden[What.RESTARTS])
        assertTrue(hidden[What.BACKGROUND].unsure)
        // The battery comes first, and that the phone does tell.
        assertEquals(false, working(fresh.copy(autostart = null))[What.BACKGROUND].unsure)
    }

    @Test
    fun theHelperComesBackOnlyWhereWirelessDebuggingIsAllowedForGood() {
        assertEquals(State.READY, working(fresh)[What.RESTARTS].state)
        val elsewhere = working(fresh.copy(battery = true, keptFrom = Need.NETWORK))
        assertEquals(Item(What.RESTARTS, State.OFF, missing = listOf("network")), elsewhere[What.RESTARTS])
        val off = working(fresh.copy(battery = true, keptFrom = Need.DEVELOPER))
        assertEquals(listOf("developer-options"), off[What.RESTARTS].missing)
        // The link itself is back either way.
        assertEquals(State.READY, elsewhere[What.BACKGROUND].state)
        assertEquals(State.NEVER, working(fresh.copy(sdk = 29))[What.RESTARTS].state)
    }

    @Test
    fun permissionsFollowTheAndroidVersion() {
        val read = "permission:android.permission.READ_EXTERNAL_STORAGE"
        assertEquals(listOf(read), working(fresh.copy(sdk = 32))[What.PHOTOS].missing)
        assertEquals(listOf(read, "permission:android.permission.WRITE_EXTERNAL_STORAGE"), working(fresh.copy(sdk = 29))[What.FILES].missing)
        assertEquals(2, working(fresh.copy(sdk = 33))[What.PHOTOS].missing.size)
    }

    @Test
    fun photosThatWereChosenOneByOneAreNotAllOfThem() {
        val chosen = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED"
        assertEquals(Item(What.PHOTOS, State.READY, By.APP, limits = listOf("some-only")), working(fresh.copy(held = setOf(chosen)))[What.PHOTOS])
        // Android gives this one too where all of them are allowed.
        assertEquals(Item(What.PHOTOS, State.READY, By.APP), working(fresh.copy(held = photoPermissions(36).toSet() + chosen))[What.PHOTOS])
    }

    @Test
    fun theComputerGetsEveryFieldAndTheIdsOfTheContract() {
        val first = body(working(fresh)).jsonObject.getValue("items").jsonArray.first().toString()
        assertEquals("""{"id":"notifications","state":"off","by":null,"missing":["notification-access"],"limits":[]}""", first)
        assertEquals(What.entries.toSet(), What.entries.mapNotNull { What.of(it.id) }.toSet())
        assertEquals("app-windows", What.APP_WINDOWS.id)
    }
}
