package dev.orither.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.ReportDrawnWhen
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.navigation3.runtime.NavBackStack
import androidx.navigation3.runtime.NavKey
import androidx.navigation3.runtime.entryProvider
import androidx.navigation3.runtime.rememberNavBackStack
import androidx.navigation3.ui.NavDisplay
import dev.orither.link.Peer
import kotlinx.serialization.Serializable

/** Every page of the app, as the way back remembers them. */
@Serializable
private sealed interface Place : NavKey {
    /** The pages of the bar. */
    @Serializable data object Tabs : Place
    @Serializable data object Access : Place
    @Serializable data class OneThing(val thing: Thing) : Place
    @Serializable data class Computer(val id: String) : Place
    @Serializable data class Look(val id: String) : Place
    @Serializable data object Advanced : Place
    @Serializable data object Licences : Place
    @Serializable data class Licence(val path: String) : Place
    @Serializable data class Trackpad(val id: String, val typing: Boolean) : Place
}

/** What the app is about now. */
private enum class About { NOTHING, PLUG_IN, LINKED, COMPUTER }

/** [linked] is the computer that was just linked. What fades out keeps the one it was about. */
/** Held together, so that a screen on its way out keeps saying what it said. [another]: there is a computer already. */
private data class Shown(val about: About, val linked: Peer? = null, val another: Boolean = false)

/**
 * The whole app: the way to a computer while there is none or another is added, the moment it is
 * linked, and Home with its pages. [guide] opens the guide, for one thing or for all that is left.
 */
@Composable
internal fun Root(guide: (Thing?) -> Unit) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val ready by backend.ready.collectAsState()
    val computers by backend.computers.collectAsState()
    var linking by rememberSaveable { mutableStateOf(false) }
    val arrived = computers.firstOrNull { it.id == memory.arrived }
    val about = when {
        !ready -> About.NOTHING
        arrived != null -> About.LINKED
        computers.isEmpty() || linking -> About.PLUG_IN
        else -> About.COMPUTER
    }
    val leave = { linking = false }
    val welcomed = {
        memory.welcomed()
        leave()
    }
    // For Android's own count of how long a start takes: from here on there is something to read.
    ReportDrawnWhen { about != About.NOTHING }
    BackHandler(enabled = about == About.LINKED || about == About.PLUG_IN && computers.isNotEmpty()) {
        if (about == About.LINKED) welcomed() else leave()
    }
    AnimatedContent(
        Shown(about, arrived.takeIf { about == About.LINKED }, computers.isNotEmpty()),
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.page),
        transitionSpec = { swap() },
        label = "root",
        // Another computer linked meanwhile takes the page over. News of the same one does not start it again.
        // By name: an enum's own hash is another one in each process, and what the pages keep is found by it.
        contentKey = { it.about.name to it.linked?.id },
    ) { shown ->
        when (shown.about) {
            About.NOTHING -> Box(Modifier.fillMaxSize())
            About.PLUG_IN -> PlugIn(shown.another, onBack = leave.takeIf { shown.another })
            About.LINKED -> {
                Linked(shown.linked ?: return@AnimatedContent, onDone = welcomed) {
                    welcomed()
                    guide(null)
                }
            }
            About.COMPUTER -> Pages(onLink = { linking = true }, guide = guide)
        }
    }
}

@Composable
private fun Pages(onLink: () -> Unit, guide: (Thing?) -> Unit) {
    val backend = LocalBackend.current
    val computers by backend.computers.collectAsState()
    val tabs = rememberTabs()
    val places = rememberNavBackStack(Place.Tabs)
    val go: (Place) -> Unit = { place -> if (places.lastOrNull() != place) places += place }
    val back: () -> Unit = { if (places.size > 1) places.removeAt(places.lastIndex) }
    LaunchedEffect(computers) { places.forget(computers.map { it.id }) }
    val step = with(LocalDensity.current) { DEEPER.roundToPx() } * if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1 else 1
    WithBar(
        tabs,
        whole = places.lastOrNull() is Place.Trackpad,
        onGo = { tab ->
            // At the side the bar stays while another page is open, and leads out of it.
            while (places.size > 1) places.removeAt(places.lastIndex)
            tabs.go(tab)
        },
    ) { rail, bar ->
        NavDisplay(
            places,
            onBack = back,
            transitionSpec = { deeper(step) },
            popTransitionSpec = { back(step) },
            predictivePopTransitionSpec = { pulled(step) },
            entryProvider = entryProvider {
                entry<Place.Tabs> {
                    Beside {
                        Strip(tabs, rail) { tab ->
                            when (tab) {
                                Tab.HOME -> Home(HomeWays(computer = { go(Place.Computer(it.id)) }, access = { go(Place.Access) }, tab = tabs::go, guide = guide, link = onLink))
                                Tab.CONTROL -> ControlPage(here = tabs.current == Tab.CONTROL) { computer, typing -> go(Place.Trackpad(computer.id, typing)) }
                                Tab.SEND -> SendPage()
                                Tab.SETTINGS -> SettingsPage(
                                    SettingsWays(
                                        computer = { go(Place.Computer(it.id)) },
                                        link = onLink,
                                        access = { go(Place.Access) },
                                        advanced = { go(Place.Advanced) },
                                        licences = { go(Place.Licences) },
                                    ),
                                )
                            }
                        }
                        bar(Modifier.align(Alignment.BottomCenter))
                    }
                }
                entry<Place.Access> {
                    Beside { AccessPage(back, onThing = { go(Place.OneThing(it)) }, onAdvanced = { go(Place.Advanced) }, onTurnOn = { guide(it) }) }
                }
                entry<Place.OneThing> { place ->
                    Beside { ThingPage(place.thing, back, onTurnOn = { guide(place.thing) }) }
                }
                entry<Place.Computer> { place ->
                    computers.firstOrNull { it.id == place.id }?.let { Beside { ComputerPage(it, back, onLook = { go(Place.Look(it.id)) }) { go(Place.Access) } } }
                }
                entry<Place.Look> { place ->
                    computers.firstOrNull { it.id == place.id }?.let { Beside { LookPage(it, back) } }
                }
                entry<Place.Advanced> { Beside { AdvancedPage(back) } }
                entry<Place.Licences> { Beside { LicencesPage(back) { go(Place.Licence(it)) } } }
                entry<Place.Licence> { Beside { LicencePage(it.path, back) } }
                entry<Place.Trackpad> { place -> computers.firstOrNull { it.id == place.id }?.let { TrackpadPage(it, place.typing, back) } }
            },
        )
    }
}

/** A page that has the rail beside it where there is one. */
@Composable
private fun Beside(page: @Composable BoxScope.() -> Unit) = Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.page).besideRail(), content = page)

/** Pages of a computer that is no longer linked have nothing to show. */
private fun NavBackStack<NavKey>.forget(linked: List<String>) {
    removeAll { place ->
        val computer = (place as? Place.Computer)?.id ?: (place as? Place.Look)?.id ?: (place as? Place.Trackpad)?.id
        computer != null && computer !in linked
    }
}
