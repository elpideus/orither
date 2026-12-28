package dev.orither.ui

import android.view.HapticFeedbackConstants
import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.orither.R
import dev.orither.feature.input.InputWay
import dev.orither.feature.input.KeyCatcher
import dev.orither.feature.input.OverLink
import dev.orither.feature.input.RemoteInput
import dev.orither.feature.input.Trackpad
import dev.orither.feature.input.trackpad
import dev.orither.link.Peer
import kotlinx.coroutines.launch

private val ARROWS = listOf(
    Triple("ArrowLeft", R.drawable.ic_arrow_left, R.string.key_left),
    Triple("ArrowUp", R.drawable.ic_arrow_up, R.string.key_up),
    Triple("ArrowDown", R.drawable.ic_arrow_down, R.string.key_down),
    Triple("ArrowRight", R.drawable.ic_arrow_right, R.string.key_right),
)

/** The keys to hold, by the names on the computer's own keyboard. */
internal fun modifiers(onWindows: Boolean): List<Pair<String, Int>> = listOf(
    RemoteInput.CONTROL to R.string.key_control,
    RemoteInput.SHIFT to R.string.key_shift,
    RemoteInput.ALT to R.string.key_alt,
    RemoteInput.META to if (onWindows) R.string.key_windows else R.string.key_super,
)

/** This phone as one computer's trackpad, for as long as it shows somewhere. */
internal class Remote(val input: RemoteInput, val trackpad: Trackpad)

/** The way of what a finger does. Null outside a stage: then it is the link to the computer. */
internal val LocalInputWay = staticCompositionLocalOf<InputWay?> { null }

@Composable
internal fun rememberRemote(peer: Peer): Remote {
    val view = LocalView.current
    val way = LocalInputWay.current
    val remote = remember(peer.id) {
        val input = RemoteInput(way ?: OverLink(peer.id)) { view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK) }
        Remote(input, Trackpad(input))
    }
    DisposableEffect(remote) { onDispose { remote.input.releaseKeys() } }
    return remote
}

/**
 * Keeps the computer taking [input] while the person can see this, and [on]. Not in the background,
 * where the computer would go on saying that a phone controls it. With [ask] the person there is
 * asked if it has to be allowed, but not again by itself after a no.
 */
@Composable
internal fun StaysOpen(input: RemoteInput, on: Boolean = true, ask: Boolean = true) {
    val asks by rememberUpdatedState(ask)
    WhileSeen(input, on) {
        if (!on) return@WhileSeen
        try {
            input.stayOpen(ask = asks && input.problem == null)
        } finally {
            input.releaseKeys()
        }
    }
}

/** Runs [work] whenever the person can see this: it ends as the app leaves the screen, and begins again as it comes back. */
@Composable
internal fun WhileSeen(vararg keys: Any?, work: suspend () -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle, *keys) { lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { work() } }
}

/** The trackpad itself, with [note] on it until a finger is, under the [name] of its computer where that is a question, and a light under each finger. */
@Composable
internal fun Pad(remote: Remote, note: String, modifier: Modifier = Modifier, name: String? = null, quiet: Boolean = true, onTouch: () -> Unit, behind: @Composable () -> Unit = {}) {
    val scheme = MaterialTheme.colorScheme
    val label = stringResource(R.string.trackpad)
    var fingers by remember { mutableStateOf(emptyList<Offset>()) }
    // Where they were last, for the light to go out there.
    var seen by remember { mutableStateOf(emptyList<Offset>()) }
    val light by animateFloatAsState(if (fingers.isEmpty()) 0f else 1f, MaterialTheme.motionScheme.fastEffectsSpec(), label = "fingers")
    Surface(
        modifier
            .trackpad(remote.trackpad, onTouch)
            .pointerInput(Unit) {
                awaitPointerEventScope {
                    while (true) {
                        // Before the trackpad has them, and without taking anything from it.
                        fingers = awaitPointerEvent(PointerEventPass.Initial).changes.filter { it.pressed }.map { it.position }
                        if (fingers.isNotEmpty()) seen = fingers
                    }
                }
            }
            .semantics { contentDescription = label },
        MaterialTheme.shapes.large,
        scheme.card,
        border = hairline(),
    ) {
        behind()
        Box(
            Modifier.fillMaxSize().drawBehind { seen.forEach { drawCircle(scheme.primary, 20.dp.toPx(), it, alpha = 0.5f * light) } }.padding(24.dp),
            Alignment.Center,
        ) {
            AnimatedContent(name to note, Modifier.graphicsLayer { alpha = 1 - light }, { swap() using null }, Alignment.Center, label = "note") { (name, note) ->
                Column(verticalArrangement = Arrangement.spacedBy(4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    name?.let { Text(it, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis) }
                    Text(note, color = if (quiet) scheme.onSurfaceVariant else scheme.onSurface, style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center)
                }
            }
        }
    }
}

/**
 * The trackpad ready to use among the app's pages. The computer is asked to take what it does at the
 * first touch, and not for a look at the page. [here] is whether the person is on it.
 */
@Composable
internal fun ControlPage(here: Boolean, onOpen: (Peer, typing: Boolean) -> Unit) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val context = LocalContext.current
    val computers by backend.computers.collectAsState()
    val computer = computers.inUse(memory.picked, connecting()) ?: return
    val remote = rememberRemote(computer)
    val input = remote.input
    val scope = rememberCoroutineScope()
    var asked by remember(computer.id) { mutableStateOf(false) }
    StaysOpen(input, on = here && computer.online, ask = asked)
    val note = when {
        !computer.online -> stringResource(if (connecting()) R.string.route_connecting else R.string.tool_offline)
        asked && input.problem != null -> whyNoInput(input.problem)
        asked && !input.ready -> stringResource(R.string.tool_waiting)
        else -> stringResource(R.string.control_hint)
    }
    val offers = offersOf(computer)
    TabPage(stringResource(R.string.tab_control)) {
        section(fills = true) {
            Pad(
                remote,
                note,
                Modifier.weight(1f).heightIn(min = if (lowScreen()) 120.dp else 220.dp).fillMaxWidth(),
                name = computer.device.name.takeIf { computers.size > 1 },
                quiet = input.problem == null || !asked,
                onTouch = {
                    if (computer.online && !input.ready) {
                        asked = true
                        scope.launch { input.open(ask = true) }
                    }
                },
            )
            Tiles(2) { index ->
                if (index == 0) {
                    Tile(stringResource(R.string.control_keyboard), R.drawable.ic_keyboard, enabled = computer.online) { onOpen(computer, true) }
                } else {
                    Tile(stringResource(R.string.control_full_screen), R.drawable.ic_full_screen, enabled = computer.online) { onOpen(computer, false) }
                }
            }
        }
        val screens = listOf(
            Triple(Tool.SCREENS, R.string.tool_screens to R.string.tool_screens_about, R.drawable.ic_screens),
            Triple(Tool.SECOND_SCREEN, R.string.tool_second_screen to R.string.tool_second_screen_about, R.drawable.ic_second_screen),
        ).filter { it.first in offers }
        // Without them there is no second column, which on its side would be empty.
        if (screens.isNotEmpty()) section(beside = true) {
            Group(stringResource(R.string.control_screens)) {
                screens.forEach { (tool, words, icon) ->
                    row {
                        NavRow(stringResource(words.first), about = stringResource(words.second), icon = icon, enabled = computer.online) {
                            backend.open(context, tool, computer.id)
                        }
                    }
                }
            }
        }
    }
}

/**
 * The phone as [peer]'s trackpad and keyboard. While [startTyping], the keyboard comes up at once and
 * stays up whatever is touched, with the trackpad filling the space above it.
 */
@Composable
internal fun TrackpadPage(peer: Peer, startTyping: Boolean, onClose: () -> Unit) {
    val view = LocalView.current
    val remote = rememberRemote(peer)
    val input = remote.input
    var typing by rememberSaveable { mutableStateOf(startTyping) }
    val catcher = remember(input) { KeyCatcher(view.context, input).apply { if (!typing) dismiss() } }
    val scope = rememberCoroutineScope()
    var zooming by remember(remote) { mutableStateOf(false) }
    ResizeForKeyboard()
    StaysOpen(input)
    DisposableEffect(catcher) {
        input.onElsewhere = catcher::forget
        onDispose {}
    }
    val label = stringResource(R.string.trackpad_typing)
    val note = when {
        !peer.online -> stringResource(R.string.tool_offline)
        input.problem != null -> whyNoInput(input.problem)
        input.ready && zooming -> stringResource(R.string.zoom_hint)
        input.ready -> stringResource(R.string.trackpad_hint)
        else -> stringResource(R.string.tool_waiting)
    }

    val side = barAtSide()
    WithoutBars(side)
    val zoom = {
        zooming = !zooming
        remote.trackpad.zooming = zooming
    }
    val keyboard = {
        typing = !typing
        if (typing) catcher.summon() else catcher.dismiss()
    }
    ToolFrame(
        side,
        bar = {
            if (side) {
                SideBar(8.dp, onClose) {
                    IconToggle(stringResource(R.string.tool_zoom), R.drawable.ic_zoom, on = zooming, onClick = zoom)
                    IconToggle(stringResource(R.string.screens_keyboard), R.drawable.ic_keyboard, on = typing, onClick = keyboard)
                }
            } else {
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    CloseTool(onClose)
                    Whose(peer, input, Modifier.weight(1f))
                    Toggle(stringResource(R.string.tool_zoom), R.drawable.ic_zoom, on = zooming, onClick = zoom)
                    Toggle(stringResource(R.string.screens_keyboard), R.drawable.ic_keyboard, on = typing, onClick = keyboard)
                }
            }
        },
        keys = { if (typing) Keys(input, side) },
        Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.page)
            .safeDrawingPadding()
            .padding(horizontal = 12.dp, vertical = 8.dp),
    ) {
        Pad(
            remote,
            note,
            quiet = input.problem == null && peer.online,
            onTouch = {
                // Touching brings back a keyboard the user put away, and asks again after a no.
                if (typing) catcher.summon()
                if (input.problem != null) scope.launch { input.open(ask = true) }
            },
            behind = {
                AndroidView({ catcher.apply { contentDescription = label } }, Modifier.size(1.dp))
                // Over the keyboard there is only just room to move a finger.
                if (side && !typing) Whose(peer, input, Modifier.padding(horizontal = 20.dp, vertical = 14.dp))
            },
        )
    }
}

/** Whose trackpad this is, and whether the computer is there. */
@Composable
private fun Whose(peer: Peer, input: RemoteInput, modifier: Modifier) {
    val ready = peer.online && input.ready
    val state = when {
        !peer.online -> R.string.route_away
        ready -> R.string.tool_ready
        input.problem == null -> R.string.tool_starting
        // The trackpad says why it is not.
        else -> null
    }
    Column(modifier) {
        Text(peer.device.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        state?.let {
            Text(
                stringResource(it),
                color = if (ready) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

/** A switch with an icon and a word, that never takes focus, which would take the soft keyboard with it. Large words would leave the bar no room for a name. */
@Composable
internal fun Toggle(label: String, @DrawableRes icon: Int, on: Boolean, onClick: () -> Unit) {
    if (largeText()) return IconToggle(label, icon, on, onClick)
    val scheme = MaterialTheme.colorScheme
    Surface(
        on,
        onClick,
        Modifier.focusProperties { canFocus = false }.semantics { role = Role.Switch },
        shape = MaterialTheme.shapes.large,
        color = if (on) scheme.primary else scheme.control,
        border = hairline(lit = on),
    ) {
        Row(Modifier.heightIn(min = 48.dp).padding(horizontal = 14.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Glyph(icon, size = 20.dp)
            Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
        }
    }
}

/**
 * The keys a phone keyboard lacks, in one row where every one has room for its word there, or in two. [narrow]
 * ones take no more width than they need, and less height where there is little. Ctrl, Shift, Alt and Super
 * are held on the computer for as long as a finger holds them; a quick tap of the first three holds it for the next key.
 */
@Composable
internal fun Keys(input: RemoteInput, narrow: Boolean) {
    val keys: @Composable () -> Unit = {
        Key(stringResource(R.string.key_escape)) { input.press("Escape") }
        Key(stringResource(R.string.key_tab)) { input.press("Tab") }
        modifiers(input.onWindows).forEach { (name, label) -> HoldKey(stringResource(label), name, input) }
        ARROWS.forEach { (name, icon, label) -> Key(stringResource(label), icon = icon) { input.press(name) } }
    }
    // A keyboard is the same way round everywhere: the arrow to the left stays on the left.
    Layout(keys) { all, constraints ->
        val gap = 8.dp.roundToPx()
        val least = KEY.roundToPx()
        val widest = maxOf(least, all.maxOf { it.minIntrinsicWidth(Constraints.Infinity) })
        val (words, arrows) = all.dropLast(ARROWS.size) to all.takeLast(ARROWS.size)
        val around = 2 * AROUND.roundToPx()
        val needed = words.sumOf { maxOf(least, it.minIntrinsicWidth(Constraints.Infinity) + around) } + gap * (words.size - 1)
        val whole = if (narrow) minOf(needed, constraints.maxWidth) else constraints.maxWidth
        fun wide(count: Int) = (whole - gap * (count - 1)) / count
        val rows = if (!narrow && wide(all.size) >= widest) listOf(all) else listOf(words, arrows)
        val tall = maxOf(least, all.maxOf { it.minIntrinsicHeight(widest) })
        // As the phone turns there can be no height at all for a moment, under a keyboard from before.
        val height = if (narrow) minOf(tall, (constraints.maxHeight - gap) / 2).coerceAtLeast(0) else tall
        val placed = rows.map { row -> shares(row.map { it.minIntrinsicWidth(height) }, whole - gap * (row.size - 1)).zip(row) { width, key -> key.measure(Constraints.fixed(width, height)) } }
        layout(whole, height * rows.size + gap * (rows.size - 1)) {
            placed.forEachIndexed { line, row ->
                row.fold(0) { x, key ->
                    key.place(x, line * (height + gap))
                    x + key.width + gap
                }
            }
        }
    }
}

/** The widths of keys that need [least] in a row of [room]: all the same, unless a long word needs some of what the short ones have left. */
internal fun shares(least: List<Int>, room: Int): List<Int> {
    val same = room / least.size
    if (least.all { it <= same }) return least.map { same }
    val all = least.sum()
    return if (all > room) least.map { it * room / all } else least.map { it + (room - all) / least.size }
}

/** The least that a finger needs. */
private val KEY = 48.dp

/** What a word has on each side of it in a key that is no wider than it must be. */
private val AROUND = 6.dp

/**
 * Ctrl, Shift, Alt or Super: down on the computer while a finger is on it, whatever else the
 * fingers do meanwhile. Lit while held, and while armed for the next key.
 */
@Composable
private fun HoldKey(label: String, name: String, input: RemoteInput) {
    val view = LocalView.current
    val held = name in input.holding
    val armed = name in input.armed
    val on = held || armed
    val state = stringResource(if (held) R.string.key_held else if (armed) R.string.key_next else R.string.standing_off)
    val scheme = MaterialTheme.colorScheme
    Box(
        Modifier
            .clip(MaterialTheme.shapes.medium)
            .background(if (on) scheme.primary else scheme.control)
            .border(hairline(lit = on), MaterialTheme.shapes.medium)
            .focusProperties { canFocus = false }
            .semantics {
                contentDescription = label
                role = Role.Button
                stateDescription = state
                // A screen reader's double tap is a quick tap of the key.
                onClick {
                    input.hold(name)
                    input.letGo(name)
                    true
                }
            }
            .pointerInput(name, input) {
                awaitEachGesture {
                    val finger = awaitFirstDown(requireUnconsumed = false).id
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    input.hold(name)
                    try {
                        // Until that finger lifts, wherever it slid to.
                        do {
                            val event = awaitPointerEvent()
                            event.changes.forEach { it.consume() }
                        } while (event.changes.any { it.id == finger && it.pressed })
                    } finally {
                        input.letGo(name)
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = if (on) scheme.onPrimary else scheme.onSurface, style = MaterialTheme.typography.labelLarge, maxLines = 1)
    }
}

/** A key that never takes focus, which would take the soft keyboard with it. */
@Composable
private fun Key(label: String, @DrawableRes icon: Int? = null, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = Modifier
            .focusProperties { canFocus = false }
            .semantics {
                contentDescription = label
                role = Role.Button
            },
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.control,
        border = hairline(),
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (icon != null) {
                Glyph(icon, size = 20.dp)
            } else {
                Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** Has the window make room for the keyboard while this shows, instead of sliding under it. */
@Composable
private fun ResizeForKeyboard() {
    val window = LocalActivity.current?.window ?: return
    DisposableEffect(window) {
        val before = window.attributes.softInputMode
        @Suppress("DEPRECATION")
        val resize = WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
        window.setSoftInputMode((before and WindowManager.LayoutParams.SOFT_INPUT_MASK_ADJUST.inv()) or resize)
        onDispose { window.setSoftInputMode(before) }
    }
}
