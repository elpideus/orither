package dev.orither.ui

import androidx.activity.ComponentActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.tryPerformAccessibilityChecks
import androidx.compose.ui.test.waitUntilExactlyOneExists
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import dev.orither.R
import dev.orither.feature.access.Need
import dev.orither.stage.FakeBackend
import dev.orither.stage.FakeLooks
import dev.orither.stage.scenes
import dev.orither.ui.guide.Brand
import dev.orither.ui.guide.Guide
import dev.orither.ui.guide.LocalBrand
import dev.orither.ui.guide.left
import kotlin.math.roundToInt
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.awaitCancellation
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The screens on a stand-in phone, against Android's own accessibility checks: names, target sizes and contrast. */
class ScreensTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()
    private val memory by lazy { Memory(rule.activity, "test") }
    private var shown by mutableStateOf<Pair<Int, @Composable () -> Unit>>(0 to {})
    private var backend by mutableStateOf(FakeBackend())
    private val looks = FakeLooks()
    private var brand by mutableStateOf(Brand.STOCK)
    private var dark by mutableStateOf(false)
    private var scale by mutableStateOf(1f)
    private val problems = mutableListOf<String>()

    @Before
    fun stage() {
        rule.activity.getSharedPreferences("test", 0).edit().clear().commit()
        rule.enableAccessibilityChecks()
        rule.setContent {
            CompositionLocalProvider(
                LocalBackend provides backend,
                LocalMemory provides memory,
                LocalLooks provides looks,
                LocalBrand provides brand,
                LocalDensity provides Density(LocalDensity.current.density, scale),
            ) {
                OritherTheme(dark) { key(shown.first) { shown.second() } }
            }
        }
    }

    private fun show(scene: String, on: Brand = Brand.STOCK, content: @Composable () -> Unit) {
        backend = FakeBackend().apply { scenes.getValue(scene)(on) }
        brand = on
        shown = shown.first + 1 to content
        rule.waitForIdle()
    }

    private fun check(what: String) {
        for (large in listOf(1f, 2f)) for (night in listOf(false, true)) {
            scale = large
            dark = night
            rule.waitForIdle()
            runCatching { rule.onRoot().tryPerformAccessibilityChecks() }
                .onFailure { failure -> wrong(failure.message.orEmpty())?.let { problems += "$what, text x$large, ${if (night) "dark" else "light"}: $it" } }
        }
        scale = 1f
        dark = false
    }

    /** [findings] without the rows that are scrolled halfway under the bar and look small for it: they scroll out again. */
    private fun wrong(findings: String): String? {
        val bar = rule.onAllNodes(isTab).fetchSemanticsNodes().minOfOrNull { it.boundsInWindow.top.roundToInt() }
        val each = findings.split("View with ").drop(1)
        if (bar == null || each.isEmpty()) return findings
        val cut = Regex("""^bounds: \[\d+,\d+]\[\d+,$bar]""")
        return each.filterNot { "TouchTargetSizeCheck" in it && cut.containsMatchIn(it) }.takeIf { it.isNotEmpty() }?.joinToString("\n")
    }

    private fun done() = assertEquals(emptyList(), problems, problems.joinToString("\n\n"))

    /** Else all the others would pass for nothing, as they do where the checks do not run. */
    @Test
    fun theChecksFindAButtonWithoutAName() {
        show("ready") { Box(Modifier.fillMaxSize(), Alignment.Center) { Box(Modifier.size(56.dp).clickable {}) } }
        check("a button without a name")
        assertEquals(4, problems.size, problems.joinToString("\n\n"))
    }

    @Test
    fun everyoneCanUseHome() {
        for (scene in scenes.keys) {
            show(scene) { Root {} }
            check("home, $scene")
        }
        done()
    }

    @Test
    fun everyoneCanUseEveryPageOfTheBar() {
        for (scene in listOf("busy", "away")) {
            show(scene) { Root {} }
            for (page in Tab.entries) {
                tab(page).performClick()
                rule.waitForIdle()
                tab(page).assertIsSelected()
                check("$page, $scene")
            }
        }
        done()
    }

    @Test
    fun aSwipeLeadsToTheNextPageButNotOnTheTrackpad() {
        show("ready") { Root {} }
        fun height(text: Int) = rule.onNodeWithText(rule.activity.getString(text)).fetchSemanticsNode().boundsInRoot.center.y
        fun swipe(height: Float, back: Boolean = false) {
            rule.onRoot().performTouchInput {
                val (left, right) = Offset(width * 0.2f, height) to Offset(width * 0.8f, height)
                if (back) swipe(left, right) else swipe(right, left)
            }
            rule.waitForIdle()
        }
        swipe(height(R.string.home_quick))
        tab(Tab.CONTROL).assertIsSelected()
        // The hint is in the middle of the trackpad, and goes with the first touch.
        val pad = height(R.string.control_hint)
        swipe(pad)
        tab(Tab.CONTROL).assertIsSelected()
        swipe(pad, back = true)
        tab(Tab.CONTROL).assertIsSelected()
        swipe(height(R.string.control_screens))
        tab(Tab.SEND).assertIsSelected()
        // Back leads Home from every page, and only from there out of the app.
        rule.runOnIdle { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        tab(Tab.HOME).assertIsSelected()
        assertFalse(rule.activity.isFinishing)
    }

    /** Home is there before the computer is, and nothing on it moves when it comes. */
    @Test
    fun aComputerThatComesMovesNothing() {
        // The pages beside it are made already, and say some of the same. Home is the first.
        fun first(text: Int) = rule.onAllNodesWithText(rule.activity.getString(text, "Studio PC")).onFirst()
        fun places() = listOf(R.string.home_quick, R.string.quick_trackpad, R.string.quick_files, R.string.quick_second_screen, R.string.home_can_use)
            .map { first(it).fetchSemanticsNode().boundsInRoot }
        for (large in listOf(1f, 2f)) {
            scale = large
            show("starting") { Root {} }
            first(R.string.route_connecting).assertExists()
            val before = places()
            rule.runOnIdle { backend.comes() }
            rule.waitForIdle()
            first(R.string.route_over_wifi).assertExists()
            assertEquals(before, places(), "text x$large")
        }
    }

    /** Whatever is waited for in a sheet comes where its skeleton was, and until then a screen reader is told what that is. */
    @Test
    fun computersAreAsLargeAsTheirSkeleton() {
        val computers = listOf(FakeBackend.peer("studio", "Studio PC", null), FakeBackend.peer("laptop", "Laptop", null))
        val waits = hasContentDescription(rule.activity.getString(R.string.computers_coming))
        var known by mutableStateOf(false)
        fun size() = rule.onNodeWithTag("choice").fetchSemanticsNode().size
        show("ready") { Box(Modifier.testTag("choice")) { if (known) ComputerChoice(computers, null, {}) else ComputersComing(computers.size) } }
        rule.waitUntilExactlyOneExists(waits, 5_000)
        check("the computers' skeleton")
        for (large in listOf(1f, 2f)) {
            scale = large
            known = false
            rule.waitUntilExactlyOneExists(waits, 5_000)
            val before = size()
            known = true
            rule.onNodeWithText("Studio PC").assertExists()
            assertEquals(before, size(), "text x$large")
        }
        done()
    }

    private val isTab = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
    private fun tab(page: Tab) = rule.onNode(isTab and hasContentDescription(rule.activity.getString(page.title)))

    @Test
    fun everyoneCanLink() {
        show("leftovers", Brand.XIAOMI) { Linked(backend.computers.value.first(), {}, {}) }
        check("linked")
        show("left") { Guide(null, {}, {}) }
        check("by cable")
        done()
    }

    /** Two computers set up one after the other: the page is about the newer one, which is then the one in use. */
    @Test
    fun theNewestComputerTakesThePageOver() {
        val (home, work) = listOf("home-pc", "work-pc").map { FakeBackend.peer(it, it, "cable") }
        fun title(name: String) = hasText(rule.activity.getString(R.string.linked_with, name))
        show("first") { Root {} }
        rule.runOnIdle {
            backend.computers.value = listOf(home)
            memory.welcome(home.id)
        }
        rule.waitUntilExactlyOneExists(title("home-pc"), 5_000)
        rule.runOnIdle {
            backend.computers.value = listOf(home, work)
            memory.welcome(work.id)
        }
        rule.waitUntilExactlyOneExists(title("work-pc"), 5_000)
        rule.waitForIdle()
        rule.onNode(title("home-pc")).assertDoesNotExist()
        rule.onNodeWithText(rule.activity.getString(R.string.linked_done)).performClick()
        rule.waitForIdle()
        assertEquals(work.id, memory.picked)
    }

    /** From a phone without a computer to Home, with nothing to tap on the way but what the computer could not do. */
    @Test
    fun aCableLeadsHome() {
        fun waitFor(text: Int, vararg names: Any) = rule.waitUntilExactlyOneExists(hasText(rule.activity.getString(text, *names)), 5_000)
        show("first") { Root {} }
        waitFor(R.string.plug_in_title)
        rule.runOnIdle { backend.plug.value = Plug.IN }
        waitFor(R.string.plugged_title)
        rule.runOnIdle {
            backend.access.value = FakeBackend.phone(extended = false)
            backend.computers.value = listOf(FakeBackend.peer("new", "Studio PC", "cable"))
            memory.welcome("new")
        }
        waitFor(R.string.linked_with, "Studio PC")
        waitFor(R.string.linked_keep_cable)
        rule.runOnIdle { backend.access.value = FakeBackend.phone() }
        waitFor(R.string.linked_unplug)
        rule.onNodeWithText(rule.activity.getString(R.string.linked_done)).performClick()
        waitFor(R.string.home_can_use, "Studio PC")
        assertEquals("new", memory.picked)
        assertEquals(null, memory.arrived)
    }

    @Test
    fun everyoneCanUseThePages() {
        val computer = backend.computers.value.first()
        for (scene in listOf("ready", "left", "plain", "basic", "restarted")) {
            show(scene) { AccessPage({}, {}, {}, {}) }
            check("access, $scene")
            for (thing in Thing.entries) {
                show(scene) { ThingPage(thing, {}, {}) }
                check("$thing, $scene")
            }
        }
        show("several") { ComputerPage(computer, {}, {}, {}) }
        check("computer")
        for (id in listOf("a", "b", "machine", "silent")) {
            show("fleet") { LookPage(FakeBackend.peer(id, "Studio PC", "local"), {}) }
            check("what $id looks like")
        }
        show("several") { ThingPage(Thing.CLIPBOARD, {}, {}) }
        check("clipboard, several")
        show("several") { ControlPage(true) { _, _ -> } }
        rule.onNodeWithText(computer.device.name).assertExists()
        check("control, several")
        show("several") { SettingsPage(SettingsWays({}, {}, {}, {}, {})) }
        check("settings")
        show("plain") { AdvancedPage({}) }
        check("advanced")
        show("ready") { TrackpadPage(computer, true, {}) }
        check("trackpad")
        done()
    }

    @Test
    fun everyoneCanUseTheGuide() {
        for (on in Brand.entries) for (thing in Thing.entries) {
            show("left", on) { Guide(thing, {}, {}) }
            check("guide, $on, $thing")
        }
        show("file") { Guide(Thing.CONTROL, {}, {}) }
        rule.onNodeWithText(rule.activity.getString(R.string.disclosure_agree)).performClick()
        rule.waitForIdle()
        check("restricted settings")
        done()
    }

    @Test
    fun theGuideWaitsForWhatThePersonAnswered() {
        fun words(text: Int) = hasText(rule.activity.getString(text))
        fun waitFor(text: Int) = rule.waitUntilExactlyOneExists(words(text), 5_000)
        // Android asks over the guide, which stays in sight behind the question.
        fun question() = rule.activityRule.scenario.moveToState(Lifecycle.State.STARTED)
        fun answered() = rule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        var ended = false
        show("elsewhere") { Guide(Thing.CONNECTED, { backend.checkingNetwork.value = true }, { ended = true }) }
        backend.forgetful = true
        rule.onNode(words(R.string.go_on)).performClick()
        waitFor(R.string.checking)
        rule.onNode(words(R.string.checking)).assertIsNotEnabled()
        check("checking")
        // However long the question is open, the guide has nothing to say about it.
        question()
        rule.mainClock.advanceTimeBy(20_000)
        answered()
        waitFor(R.string.checking)
        // Perhaps they tapped "Cancel", which nobody told Orither: they can go on, and nothing is claimed.
        rule.mainClock.advanceTimeBy(12_000)
        waitFor(R.string.ask_again)
        rule.onNode(words(R.string.ask_again)).assertIsEnabled()
        rule.onNode(words(R.string.again_title)).assertDoesNotExist()
        rule.runOnIdle { backend.checkingNetwork.value = false }
        waitFor(R.string.again_title)
        check("asked in vain")
        rule.onNode(words(R.string.ask_again)).performClick()
        waitFor(R.string.checking)
        rule.runOnIdle {
            backend.done(Need.NETWORK)
            backend.checkingNetwork.value = false
        }
        rule.waitUntil(5_000) { ended }
        done()
    }

    @Test
    fun nothingAsksTheComputerInTheBackground() {
        var asking = 0
        var begun = 0
        show("ready") {
            WhileSeen {
                asking++
                begun++
                try {
                    awaitCancellation()
                } finally {
                    asking--
                }
            }
        }
        assertEquals(1 to 1, asking to begun)
        // A dialog over the app hides nothing of it.
        rule.activityRule.scenario.moveToState(Lifecycle.State.STARTED)
        assertEquals(1 to 1, asking to begun)
        rule.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        assertEquals(0 to 1, asking to begun)
        rule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        rule.waitForIdle()
        assertEquals(1 to 2, asking to begun)
    }

    @Test
    fun whatNoSurfaceLiesUnderCanBeRead() {
        var words = Color.Unspecified
        var written = Color.Unspecified
        show("ready") {
            words = LocalContentColor.current
            written = MaterialTheme.colorScheme.onSurface
        }
        for (night in listOf(true, false)) {
            dark = night
            rule.waitForIdle()
            assertEquals(written, words)
        }
    }

    @Test
    fun developerOptionsThatAreOffAreNamedWhereSomethingIsMissing() {
        fun words(text: Int) = hasText(rule.activity.getString(text))
        show("developer") { Root {} }
        rule.waitUntilExactlyOneExists(words(R.string.developer_off), 5_000)
        rule.onNode(words(R.string.access_all_on)).assertDoesNotExist()
        check("Developer options off")
        show("developer") { ComputerPage(backend.computers.value.first(), {}, {}, {}) }
        rule.onNode(words(R.string.developer_off)).assertDoesNotExist()
        rule.onNode(words(R.string.computer_check)).performClick()
        rule.waitUntilExactlyOneExists(words(R.string.found_fine_but), 5_000)
        rule.onNode(words(R.string.found_fine)).assertDoesNotExist()
        check("Developer options off, the connection checked")
        done()
    }

    @Test
    fun whatWasStoppedCanBeAllowedAgain() {
        fun words(text: Int) = hasText(rule.activity.getString(text, "Studio PC"))
        show("stopped") { Root {} }
        check("stopped")
        rule.onNode(words(R.string.use_stop)).performClick()
        rule.waitUntilExactlyOneExists(words(R.string.stopped_camera), 5_000)
        rule.onNode(words(R.string.use_camera)).assertDoesNotExist()
        rule.onAllNodes(words(R.string.stopped_allow)).onFirst().performClick()
        rule.waitForIdle()
        rule.onNode(words(R.string.stopped_microphone)).assertDoesNotExist()
        show("stopped") { ThingPage(Thing.MICROPHONE, {}, {}) }
        rule.onNode(words(R.string.stopped_camera)).assertDoesNotExist()
        rule.onNode(words(R.string.stopped_allow)).performClick()
        rule.onNode(words(R.string.stopped_microphone)).assertDoesNotExist()
        done()
    }

    @Test
    fun theGuideMovesOnOnceTheSwitchIsOn() {
        fun tap(text: Int) = rule.onNodeWithText(rule.activity.getString(text)).performClick()
        var ended = false
        show("left") { Guide(null, { backend.returned(it) }, { ended = true }) }
        // Several things are off, so the cable comes first, and the steps for whoever has none.
        tap(R.string.by_cable_by_hand)
        tap(R.string.disclosure_agree)
        tap(R.string.open_settings)
        rule.waitUntilExactlyOneExists(hasText(rule.activity.getString(R.string.step_awake)), 5_000)
        val skipped = mutableSetOf<Set<String>>()
        while (!ended) {
            tap(R.string.not_now)
            rule.waitForIdle()
            assertTrue(ended || skipped.add(memory.skipped), "a step came back after it was skipped")
        }
        // What was skipped is not asked for again by itself.
        assertEquals(emptyList(), backend.access.value.left() + backend.ownNeeds - memory.skipped)
    }
}
