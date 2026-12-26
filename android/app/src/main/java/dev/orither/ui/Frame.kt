package dev.orither.ui

import androidx.activity.compose.LocalActivity
import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.areStatusBarsVisible
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.size
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.orither.R
import kotlin.math.min

/** How thick the bar of a tool is, along the top or down the side. */
internal val TOOL_BAR = 48.dp

/** From this width on a low window has room for a tool's bar at its side. */
private const val SIDE_FROM = 500

/** Whether a tool that fills any shape has its bar at the side: where the height is what it lacks. */
@Composable
internal fun barAtSide(): Boolean = lowScreen() && LocalConfiguration.current.screenWidthDp >= SIDE_FROM

/** Whether a picture of [shape], its width over its height, gets larger in a window with the [bar] at its side than under it. */
internal fun largerBesideBar(width: Float, height: Float, bar: Float, shape: Float): Boolean =
    min(width - bar, height * shape) > min(width, (height - bar) * shape)

/**
 * A tool in all of the window: its bar over it and the [keys] under it or, with [side], the one at its start and
 * the others at its end, since a phone's keyboard leaves no height for them there. The tool itself stays the same
 * one however it is turned, and so do the pictures and the typing in it.
 */
@Composable
internal fun ToolFrame(side: Boolean, bar: @Composable () -> Unit, keys: @Composable () -> Unit, modifier: Modifier = Modifier, tool: @Composable () -> Unit) {
    Layout({ Box { bar() }; Box { keys() }; Box(propagateMinConstraints = true) { tool() } }, modifier) { (bar, keys, tool), constraints ->
        val gap = 8.dp.roundToPx()
        val (whole, tall) = constraints.maxWidth to constraints.maxHeight
        fun after(size: Int) = if (size > 0) size + gap else 0
        val placedBar = bar.measure(if (side) Constraints(maxWidth = TOOL_BAR.roundToPx(), minHeight = tall, maxHeight = tall) else Constraints(minWidth = whole, maxWidth = whole))
        val placedKeys = keys.measure(if (side) Constraints(maxWidth = whole * 3 / 5, maxHeight = tall) else Constraints(maxWidth = whole))
        val left = if (side) after(placedBar.width) else 0
        val top = if (side) 0 else after(placedBar.height)
        val right = if (side) after(placedKeys.width) else 0
        val bottom = if (side) 0 else after(placedKeys.height)
        val placedTool = tool.measure(Constraints.fixed(whole - left - right, (tall - top - bottom).coerceAtLeast(0)))
        layout(whole, tall) {
            placedBar.placeRelative(0, 0)
            placedTool.placeRelative(left, top)
            placedKeys.placeRelative(whole - placedKeys.width, tall - placedKeys.height)
        }
    }
}

/** How tall each button of a bar at the side is, and how far apart they are. */
internal data class SideButtons(val tall: Int, val apart: Int)

/** Shares a bar's height among its [count] buttons. Where the soft keyboard leaves too little, they move together and each gives up the same. */
internal fun sideButtons(count: Int, room: Int, full: Int, gap: Int): SideButtons {
    if (count * full + (count - 1) * gap <= room) return SideButtons(full, gap)
    val close = gap / 2
    return SideButtons(((room - (count - 1) * close) / count).coerceIn(0, full), close)
}

/** A bar at the side: the way out at its top, [buttons] at its bottom, and [middle] in what is left between them. */
@Composable
internal fun SideBar(gap: Dp, onClose: () -> Unit, middle: @Composable () -> Unit = {}, buttons: @Composable () -> Unit) {
    Layout({ Box { middle() }; CloseTool(onClose); buttons() }, Modifier.fillMaxHeight()) { parts, constraints ->
        val (between, all) = parts.first() to parts.drop(1)
        val wide = TOOL_BAR.roundToPx()
        val room = constraints.maxHeight
        val (tall, apart) = sideButtons(all.size, room, wide, gap.roundToPx())
        val placed = all.map { it.measure(Constraints(maxWidth = wide, maxHeight = tall)) }
        val left = (room - all.size * (tall + apart)).coerceAtLeast(0)
        val placedBetween = between.measure(Constraints(maxWidth = wide, maxHeight = left))
        layout(wide, room) {
            placed.first().placeRelative(0, 0)
            if (left > 0) placedBetween.placeRelative(0, tall + apart)
            placed.drop(1).asReversed().forEachIndexed { index, button -> button.placeRelative(0, room - tall - index * (tall + apart)) }
        }
    }
}

/** The way out of a tool. It never takes focus, which would take the soft keyboard with it. */
@Composable
internal fun CloseTool(onClose: () -> Unit) {
    val close = stringResource(R.string.close)
    IconButton(onClose, Modifier.focusProperties { canFocus = false }.semantics { contentDescription = close }) { Glyph(R.drawable.ic_close) }
}

/** A [Toggle] with its icon alone, for a bar at the side. */
@Composable
internal fun IconToggle(label: String, @DrawableRes icon: Int, on: Boolean, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        on,
        onClick,
        Modifier.size(TOOL_BAR).focusProperties { canFocus = false }.semantics {
            role = Role.Switch
            contentDescription = label
        },
        shape = MaterialTheme.shapes.large,
        color = if (on) scheme.primary else scheme.control,
        border = hairline(lit = on),
    ) {
        Box(contentAlignment = Alignment.Center) { Glyph(icon, size = 20.dp) }
    }
}

/**
 * Puts the clock away while a tool shows that needs all the height there is, and with [buttons] the phone's own
 * ones too, which Android explains the first time. A swipe from an edge brings them back for a moment.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun WithoutBars(on: Boolean, buttons: Boolean = false) {
    val window = LocalActivity.current?.window ?: return
    if (!on) return
    val bars = remember(window) { WindowInsetsControllerCompat(window, window.decorView) }
    val types = if (buttons) WindowInsetsCompat.Type.systemBars() else WindowInsetsCompat.Type.statusBars()
    val back = WindowInsets.areStatusBarsVisible
    // Android forgets that they are to be away when the phone is turned meanwhile.
    LaunchedEffect(bars, types, back) {
        bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (back) bars.hide(types)
    }
    DisposableEffect(bars, types) { onDispose { bars.show(types) } }
}
