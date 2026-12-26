package dev.orither.ui

import android.os.SystemClock
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.orither.R
import dev.orither.feature.access.Item
import dev.orither.feature.access.What
import dev.orither.link.Peer
import dev.orither.ui.guide.NOTICES
import dev.orither.ui.guide.cableLeads
import dev.orither.ui.guide.left
import dev.orither.ui.guide.stepsFor
import kotlinx.coroutines.delay

/**
 * The computer in use: the one picked, as long as it can be reached or no other can. While they are
 * all [connecting] it stays the one picked, whichever answers first.
 */
internal fun List<Peer>.inUse(picked: String?, connecting: Boolean): Peer? {
    val chosen = firstOrNull { it.id == picked }
    return chosen?.takeIf { it.online || connecting } ?: firstOrNull { it.online } ?: chosen ?: firstOrNull()
}

@StringRes
internal fun routeWords(route: String?): Int = when (route) {
    "cable" -> R.string.route_over_cable
    "local" -> R.string.route_over_wifi
    "nearby" -> R.string.route_over_bluetooth
    "internet", "relay" -> R.string.route_over_internet
    else -> R.string.route_connected
}

@DrawableRes
internal fun routeIcon(peer: Peer): Int = when (peer.route.takeIf { peer.online }) {
    "cable" -> R.drawable.ic_cable
    "nearby" -> R.drawable.ic_bluetooth
    "internet", "relay" -> R.drawable.ic_globe
    null -> if (peer.online) R.drawable.ic_wifi else R.drawable.ic_away
    else -> R.drawable.ic_wifi
}

/** Where Home leads. */
internal class HomeWays(
    val computer: (Peer) -> Unit,
    val access: () -> Unit,
    val tab: (Tab) -> Unit,
    /** Opens the guide for one thing, or for all that is left. */
    val guide: (Thing?) -> Unit,
    val link: () -> Unit,
)

/** Which computer, what it uses now, what the phone can do for it at once, and what it can use. */
@Composable
internal fun Home(ways: HomeWays) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val computers by backend.computers.collectAsState()
    val computer = computers.inUse(memory.picked, connecting()) ?: return
    var switching by rememberSaveable { mutableStateOf(false) }
    LifecycleResumeEffect(Unit) {
        backend.hurry()
        backend.lookAgain()
        onPauseOrDispose {}
    }
    TabPage(stringResource(R.string.app_name)) {
        section { ComputerCard(computer, onSwitch = { switching = true }.takeIf { computers.size > 1 }) { ways.computer(computer) } }
        section(beside = true) {
            val alone by backend.alone.collectAsState()
            if (alone.lacksDeveloper) LacksDeveloper()
            HappeningNow(computers)
            StoppedUses(computers)
            NoticesOff { ways.guide(Thing.CONNECTED) }
        }
        section { QuickActions(computer, ways) }
        section(beside = true) { CanUse(computer, ways) }
    }
    if (switching) {
        ComputerSwitcher(computers, computer, onDismiss = { switching = false }, onLink = ways.link) { memory.pick(it.id) }
    }
}

/** What computers use of this phone at this moment, each with its end in reach. */
@Composable
private fun HappeningNow(computers: List<Peer>) {
    val backend = LocalBackend.current
    val uses by backend.uses.collectAsState()
    val now by produceState(SystemClock.elapsedRealtime(), uses) {
        while (uses.isNotEmpty()) {
            value = SystemClock.elapsedRealtime()
            delay(MINUTE_MS / 4)
        }
    }
    Group(stringResource(R.string.home_now)) {
        uses.forEach { use ->
            val computer = computers.firstOrNull { it.id == use.peer } ?: return@forEach
            val (words, icon) = lookOf(use.what) ?: return@forEach
            row(use.what to use.peer) {
                val minutes = ((now - use.since) / MINUTE_MS).coerceAtLeast(0).toInt()
                ActionRow(
                    stringResource(words, computer.device.name),
                    if (minutes < 1) stringResource(R.string.use_just_now) else pluralStringResource(R.plurals.use_minutes, minutes, minutes),
                    icon,
                    stringResource(R.string.use_stop),
                ) { backend.stop(use) }
            }
        }
    }
}

/** What the person ended with "Stop", of [whats], and the way to allow it again. */
@Composable
internal fun StoppedUses(computers: List<Peer>, whats: Collection<What> = What.entries) {
    val backend = LocalBackend.current
    val stopped by backend.stopped.collectAsState()
    Group {
        stopped.filter { it.what in whats }.sortedBy { it.what }.forEach { stop ->
            val computer = computers.firstOrNull { it.id == stop.peer } ?: return@forEach
            val words = if (stop.what == What.CAMERA) R.string.stopped_camera else R.string.stopped_microphone
            val icon = if (stop.what == What.CAMERA) R.drawable.ic_camera else R.drawable.ic_microphone
            row(stop.what to stop.peer) {
                ActionRow(stringResource(words, computer.device.name), stringResource(R.string.stopped_by_you), icon, stringResource(R.string.stopped_allow)) { backend.allowAgain(stop) }
            }
        }
    }
}

/** Orither may show no notifications of its own, which only they themselves could say. Not once the person set that aside. */
@Composable
private fun NoticesOff(onTurnOn: () -> Unit) {
    if (NOTICES !in ownNeeds() - LocalMemory.current.skipped) return
    Group {
        row { ActionRow(stringResource(R.string.settings_notices), stringResource(R.string.notices_off), R.drawable.ic_bell, stringResource(R.string.turn_on), onAction = onTurnOn) }
    }
}

private const val MINUTE_MS = 60_000L

/** In words and a picture, how a computer uses this phone. Null for what is over in a moment. */
private fun lookOf(what: What): Pair<Int, Int>? = when (what) {
    What.SCREEN -> R.string.use_screen to R.drawable.ic_screen
    What.APP_WINDOWS -> R.string.use_app to R.drawable.ic_open_out
    What.MICROPHONE -> R.string.use_microphone to R.drawable.ic_microphone
    What.CAMERA -> R.string.use_camera to R.drawable.ic_camera
    What.SPEAKER -> R.string.use_speaker to R.drawable.ic_speaker
    else -> null
}

/** The four things people open the app for. While the computer is away they stay in place: what is sent goes later, and the others are unlit. */
@Composable
private fun QuickActions(computer: Peer, ways: HomeWays) {
    val backend = LocalBackend.current
    val context = LocalContext.current
    val offers = offersOf(computer)
    val send = rememberSending(computer)
    val actions = listOfNotNull(
        Action(R.string.quick_trackpad, R.drawable.ic_pointer) { ways.tab(Tab.CONTROL) },
        Action(R.string.quick_files, R.drawable.ic_file, later = true, send.files).takeIf { Tool.FILES in offers },
        Action(R.string.quick_clipboard, R.drawable.ic_clipboard, later = true, send.clipboard),
        Action(R.string.quick_second_screen, R.drawable.ic_second_screen) { backend.open(context, Tool.SECOND_SCREEN, computer.id) }.takeIf { Tool.SECOND_SCREEN in offers },
    )
    Column {
        Heading(stringResource(R.string.home_quick))
        Tiles(actions.size) { index -> actions[index].let { Tile(stringResource(it.title), it.icon, enabled = computer.online || it.later, small = true, onClick = it.go) } }
        GoesLater(computer)
    }
}

private class Action(@param:StringRes val title: Int, @param:DrawableRes val icon: Int, val later: Boolean = false, val go: () -> Unit)

/** What [computer] takes, as it said last until it says it again. */
@Composable
internal fun offersOf(computer: Peer): Set<Tool> {
    val backend = LocalBackend.current
    val offers by backend.offers.collectAsState()
    return offers[computer.id] ?: ALWAYS_OFFERED
}

/** How much of the phone the computer can use, and the one next thing to turn on. */
@Composable
private fun CanUse(computer: Peer, ways: HomeWays) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val access by backend.access.collectAsState()
    val alone by backend.alone.collectAsState()
    val on = Thing.entries.filter { access.standing(it).works }
    // Each step skipped was offered once: the page of everything still has it.
    val left = access.left() - memory.skipped
    Group(stringResource(R.string.home_can_use, computer.device.name)) {
        row { OnRow(on - Thing.CONNECTED, accessWords(access), ways.access) }
        if (access.waitsForWifi(alone)) {
            row { AllowWifi() }
        } else if (access.cableLeads(alone, memory)) {
            row { ActionRow(stringResource(R.string.by_cable_short), null, R.drawable.ic_cable, stringResource(R.string.by_cable_how), main = true) { ways.guide(null) } }
        } else {
            access.starter(alone)?.let { row { StarterRow(it) } }
            if (stepsFor(left).isNotEmpty()) {
                row {
                    val next = access.lacking(left).firstOrNull()
                    ActionRow(
                        stringResource(next?.title ?: R.string.left_more),
                        next?.let { stringResource(access.standing(it).word) },
                        next?.icon ?: R.drawable.ic_tune,
                        stringResource(R.string.turn_on),
                        main = true,
                    ) { ways.guide(next) }
                }
            }
        }
    }
}

/** What works, at a glance: a small picture for each. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OnRow(on: List<Thing>, words: String, onOpen: () -> Unit) {
    val names = on.map { stringResource(it.title) }.joinToString()
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.clickable(role = Role.Button, onClick = onOpen).padding(horizontal = 16.dp, vertical = 14.dp), Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(words, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
            Glyph(R.drawable.ic_next, tint = dim)
        }
        if (on.isNotEmpty()) {
            // Always one line: with little room they stand closer.
            Row(Modifier.clearAndSetSemantics { contentDescription = names }) {
                on.forEach { Box(Modifier.weight(1f, fill = false).width(25.dp)) { Glyph(it.icon, tint = dim, size = 17.dp) } }
            }
        }
    }
}

/** "Everything is on", or that some of it is not, or how many things are. */
@Composable
private fun accessWords(access: List<Item>): String {
    // To stay connected is not something a computer uses.
    val there = Thing.entries.filter { it.switchable && access.standing(it) != Standing.NEVER }
    val on = there.count { access.standing(it).works }
    return when {
        there.any { access.standing(it) == Standing.PARTLY } -> stringResource(R.string.access_not_all)
        on == there.size -> stringResource(R.string.access_all_on)
        on == 0 -> stringResource(R.string.access_none_on)
        else -> pluralStringResource(R.plurals.access_on, on, on)
    }
}

/** The computer in use, and how it is reached. */
@Composable
internal fun ComputerCard(computer: Peer, onSwitch: (() -> Unit)?, onOpen: () -> Unit) {
    val touches = remember { MutableInteractionSource() }
    Surface(onOpen, Modifier.fillMaxWidth().givesWay(touches), shape = MaterialTheme.shapes.large, color = MaterialTheme.colorScheme.card, border = hairline(), interactionSource = touches) {
        val sides = Modifier.padding(horizontal = 16.dp)
        Column(Modifier.padding(vertical = 16.dp), Arrangement.spacedBy(16.dp)) {
            val large = largeText()
            // The button's own room ends the row, so that its sign lines up with what else ends the rows of the page.
            Row(Modifier.padding(start = 16.dp, end = if (onSwitch != null) 8.dp else 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Greets(computer.online, MaterialTheme.colorScheme.primary) { ComputerPicture(computer, 56.dp) }
                Spacer(Modifier.width(16.dp))
                if (large) Spacer(Modifier.weight(1f)) else ComputerWords(computer, Modifier.weight(1f))
                onSwitch?.let {
                    val label = stringResource(R.string.home_switch)
                    IconButton(it, Modifier.semantics { contentDescription = label }) { Glyph(R.drawable.ic_switch) }
                }
            }
            // Beside the picture large text would break in the middle of words.
            if (large) ComputerWords(computer, sides)
            // The card has its new height at once, and what is below glides there.
            AnimatedVisibility(!computer.online && !connecting(), enter = Coming, exit = ExitTransition.None) {
                Text(stringResource(R.string.home_away), sides, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

/** A computer's name, and how it is reached. */
@Composable
internal fun ComputerWords(computer: Peer, modifier: Modifier = Modifier) {
    Column(modifier, Arrangement.spacedBy(2.dp)) {
        val (small, normal) = MaterialTheme.typography.run { titleMedium.fontSize to titleLargeEmphasized.fontSize }
        Text(
            computer.device.name,
            autoSize = TextAutoSize.StepBased(minFontSize = small, maxFontSize = normal),
            style = MaterialTheme.typography.titleLargeEmphasized.copy(lineHeight = 1.25.em),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        val coming = !computer.online && connecting()
        AnimatedContent(Triple(coming, routeIcon(computer), routeOf(computer)), transitionSpec = { swap() using null }, label = "route") { (coming, icon, words) ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val dim = MaterialTheme.colorScheme.onSurfaceVariant
                // As high as a line, so that the sign stands beside the first when there are two.
                val line = with(LocalDensity.current) { MaterialTheme.typography.bodyMedium.lineHeight.toDp() }
                Box(Modifier.size(18.dp, line), Alignment.Center) {
                    if (coming) {
                        CircularProgressIndicator(Modifier.size(14.dp).clearAndSetSemantics {}, dim, strokeWidth = 1.5.dp, trackColor = Color.Transparent)
                    } else {
                        Glyph(icon, tint = dim, size = 18.dp)
                    }
                }
                Box {
                    // The room for what it will most likely say, which takes a second line with large text.
                    if (coming) Text(stringResource(R.string.route_over_wifi), Modifier.alpha(0f).clearAndSetSemantics {}, style = MaterialTheme.typography.bodyMedium)
                    Text(words, color = dim, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
}

@Composable
internal fun routeOf(computer: Peer): String = stringResource(
    when {
        computer.online -> routeWords(computer.route)
        connecting() -> R.string.route_connecting
        else -> R.string.route_away
    },
)

/** Whether a computer that is not there may only be on its way. */
@Composable
internal fun connecting(): Boolean = LocalBackend.current.connecting.collectAsState().value

/** Every linked computer, to pick the one in use, and the way to link another. */
@Composable
private fun ComputerSwitcher(computers: List<Peer>, inUse: Peer, onDismiss: () -> Unit, onLink: () -> Unit, onPick: (Peer) -> Unit) {
    Sheet(stringResource(R.string.home_computers), onDismiss) {
        Group {
            computers.forEach { computer ->
                row(computer.id) {
                    ComputerRow(computer, chosen = computer.id == inUse.id) {
                        onPick(computer)
                        onDismiss()
                    }
                }
            }
        }
        Group {
            row {
                NavRow(stringResource(R.string.link_another), icon = R.drawable.ic_plus) {
                    onDismiss()
                    onLink()
                }
            }
        }
    }
}
