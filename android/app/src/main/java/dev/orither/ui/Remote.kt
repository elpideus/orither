package dev.orither.ui

import android.view.HapticFeedbackConstants
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.BorderStroke
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import dev.orither.R
import dev.orither.feature.input.KeyCatcher
import dev.orither.feature.input.RemoteInput
import dev.orither.feature.input.Trackpad
import dev.orither.feature.input.trackpad
import dev.orither.link.Peer
import kotlinx.coroutines.launch

private val ARROWS = listOf(
    Triple("ArrowLeft", R.drawable.ic_arrow_left, R.string.remote_key_left),
    Triple("ArrowUp", R.drawable.ic_arrow_up, R.string.remote_key_up),
    Triple("ArrowDown", R.drawable.ic_arrow_down, R.string.remote_key_down),
    Triple("ArrowRight", R.drawable.ic_arrow_right, R.string.remote_key_right),
)
private val MODIFIERS = listOf(
    RemoteInput.CONTROL to R.string.remote_key_control,
    RemoteInput.ALT to R.string.remote_key_alt,
    RemoteInput.META to R.string.remote_key_super,
)

/**
 * The phone as [peer]'s trackpad and keyboard. The keyboard comes up at once and
 * stays up whatever is touched, with the trackpad filling the space above it.
 */
@Composable
internal fun Remote(peer: Peer, onClose: () -> Unit) {
    val view = LocalView.current
    val input = remember(peer.id) {
        RemoteInput(peer.id) { view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK) }
    }
    val trackpad = remember(input) { Trackpad(input) }
    val catcher = remember(input) { KeyCatcher(view.context, input) }
    val scope = rememberCoroutineScope()
    var zooming by remember(trackpad) { mutableStateOf(false) }
    ResizeForKeyboard()
    BackHandler(onBack = onClose)
    LaunchedEffect(input) { input.stayOpen() }
    DisposableEffect(catcher) {
        input.onElsewhere = catcher::forget
        onDispose {
            input.releaseKeys()
            catcher.dismiss()
        }
    }
    // Touching brings back a keyboard the user put away, and asks again after a no.
    val touched = {
        catcher.summon()
        if (input.problem != null) scope.launch { input.open(ask = true) }
    }
    val note = when {
        !peer.online -> stringResource(R.string.remote_offline)
        input.problem != null -> input.problem.orEmpty()
        input.ready && zooming -> stringResource(R.string.remote_zoom_hint)
        input.ready -> stringResource(R.string.remote_hint)
        else -> stringResource(R.string.remote_waiting)
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(Palette.Background)
            .safeDrawingPadding()
            .padding(horizontal = 12.dp, vertical = 8.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        Bar(peer, ready = peer.online && input.ready, onClose) {
            if (input.canZoom) {
                Toggle(stringResource(R.string.remote_zoom), R.drawable.ic_zoom, on = zooming) {
                    zooming = !zooming
                    trackpad.zooming = zooming
                }
            }
        }
        Tile(Modifier.weight(1f).fillMaxWidth().trackpad(trackpad, touched), shape = Shapes.Tile) {
            AndroidView({ catcher }, Modifier.size(1.dp))
            Box(Modifier.fillMaxSize().padding(24.dp), Alignment.Center) {
                val quiet = input.problem == null && peer.online
                Text(note, color = if (quiet) Palette.Dim else Palette.Text, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
            }
        }
        Keys(input)
    }
}

@Composable
internal fun Bar(peer: Peer, ready: Boolean, onClose: () -> Unit, trailing: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        // Never takes focus, which would take the soft keyboard with it.
        IconButton(onClose, Modifier.focusProperties { canFocus = false }) {
            Glyph(R.drawable.ic_close, size = 22.dp)
        }
        Column(Modifier.weight(1f)) {
            Text(peer.device.name, color = Palette.Text, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                StatusDot(ready)
                Text(
                    stringResource(if (ready) R.string.remote_ready else R.string.remote_title),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
        trailing()
    }
}

/** A switch with an icon and a word, that never takes focus, which would take the soft keyboard with it. */
@Composable
internal fun Toggle(label: String, @DrawableRes icon: Int, on: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = Modifier
            .height(40.dp)
            .focusProperties { canFocus = false }
            .semantics {
                role = Role.Switch
                stateDescription = if (on) "on" else "off"
            },
        shape = Shapes.Small,
        color = if (on) Palette.Accent else Palette.Surface,
        contentColor = if (on) Palette.OnAccent else Palette.Text,
        border = BorderStroke(1.dp, Palette.Border),
    ) {
        Row(Modifier.padding(horizontal = 12.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Glyph(icon, size = 18.dp, tint = LocalContentColor.current)
            Text(label, style = MaterialTheme.typography.labelMedium, maxLines = 1)
        }
    }
}

/**
 * The keys a phone keyboard lacks. Ctrl, Alt and Super are held on the computer for as long
 * as a finger holds them; a quick tap of Ctrl or Alt holds it for the next key instead.
 */
@Composable
internal fun Keys(input: RemoteInput, modifier: Modifier = Modifier) {
    // Two rows, so every key keeps a full-size target at any phone width and font size.
    Column(modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().height(48.dp), Arrangement.spacedBy(8.dp)) {
            Key(stringResource(R.string.remote_key_escape)) { input.press("Escape") }
            Key(stringResource(R.string.remote_key_tab)) { input.press("Tab") }
            MODIFIERS.forEach { (name, label) -> HoldKey(stringResource(label), name, input) }
        }
        Row(Modifier.fillMaxWidth().height(48.dp), Arrangement.spacedBy(8.dp)) {
            ARROWS.forEach { (name, icon, label) -> Key(stringResource(label), icon = icon) { input.press(name) } }
        }
    }
}

/**
 * Ctrl, Alt or Super: down on the computer while a finger is on it, whatever else the
 * fingers do meanwhile. Lit while held, and while armed for the next key.
 */
@Composable
private fun RowScope.HoldKey(label: String, name: String, input: RemoteInput) {
    val view = LocalView.current
    val held = name in input.holding
    val armed = name in input.armed
    val on = held || armed
    val shape = Shapes.Small
    Box(
        Modifier
            .weight(1f)
            .fillMaxHeight()
            .clip(shape)
            .background(if (on) Palette.Accent else Palette.Surface)
            .border(1.dp, Palette.Border, shape)
            .focusProperties { canFocus = false }
            .semantics {
                contentDescription = label
                role = Role.Button
                stateDescription = when {
                    held -> "held"
                    armed -> "on for the next key"
                    else -> "off"
                }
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
        Text(label, color = if (on) Palette.OnAccent else Palette.Text, style = MaterialTheme.typography.labelMedium, maxLines = 1)
    }
}

/** A key that never takes focus, which would take the soft keyboard with it. */
@Composable
private fun RowScope.Key(label: String, @DrawableRes icon: Int? = null, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = Modifier
            .weight(1f)
            .fillMaxHeight()
            .focusProperties { canFocus = false }
            .semantics {
                contentDescription = label
                role = Role.Button
            },
        shape = Shapes.Small,
        color = Palette.Surface,
        contentColor = Palette.Text,
        border = BorderStroke(1.dp, Palette.Border),
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (icon != null) {
                Glyph(icon, size = 20.dp, tint = LocalContentColor.current)
            } else {
                Text(label, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
