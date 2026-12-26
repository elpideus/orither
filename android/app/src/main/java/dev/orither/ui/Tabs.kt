package dev.orither.ui

import android.animation.ValueAnimator
import android.view.HapticFeedbackConstants
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp

/** How far the bump reaches into a page, from below or from the side, and what the [bar] below the pages or the [rail] beside them takes. */
internal class BarRoom(val bottom: Dp = 0.dp, val side: Dp = 0.dp, val bar: Dp = 0.dp, val rail: Dp = 0.dp)

internal val LocalBarRoom = compositionLocalOf { BarRoom() }

/** Between the top of the bump and what is on the page. */
private val APART = 6.dp

/** From this width on, or below this height, the pages' bar stands at the side. */
private val WIDE = 600.dp
private val LOW = 480.dp

/** How far a page comes from when the bar stands at the side. */
private val RISE = 48.dp

private val TravelSaver = Saver<Travel, Int>(save = { it.current }, restore = { Travel(it, Tab.entries.size) })

/** Which page the app is on, and the way to the others. */
internal class Tabs(val travel: Travel, private val onGo: (Tab) -> Unit) {
    val current: Tab get() = Tab.entries[travel.current]
    fun go(tab: Tab) = onGo(tab)
}

@Composable
internal fun rememberTabs(): Tabs {
    val travel = rememberSaveable(saver = TravelSaver) { Travel(Tab.HOME.ordinal, Tab.entries.size) }
    val scope = rememberCoroutineScope()
    val view = LocalView.current
    return remember(travel, scope, view) {
        Tabs(travel) { tab ->
            if (tab.ordinal != travel.current) view.tick()
            travel.calm = !ValueAnimator.areAnimatorsEnabled()
            travel.go(tab.ordinal, scope)
        }
    }
}

private fun android.view.View.tick() = performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)

/**
 * The bar beside or below [content], which is told whether it stands at the side. A page then leaves it
 * its room with [besideRail]. While something is [whole], it has all of the window, and no bar is there.
 */
@Composable
internal fun WithBar(tabs: Tabs, whole: Boolean, onGo: (Tab) -> Unit, content: @Composable (rail: Boolean, bar: @Composable (Modifier) -> Unit) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val rail = maxWidth >= WIDE || maxHeight < LOW
        val safe = WindowInsets.safeDrawing.asPaddingValues()
        val look = if (rail) rememberBarLook(true, maxHeight, safe.calculateTopPadding(), safe.calculateBottomPadding()) else rememberBarLook(false, maxWidth)
        val direction = LocalLayoutDirection.current
        val under = if (rail) safe.calculateStartPadding(direction) else WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        val room = if (rail) BarRoom(side = BUMP + APART, rail = look.side + under) else BarRoom(bottom = BUMP + APART, bar = look.room + under)
        // The same pages wherever the bar stands: turning the phone starts nothing over.
        CompositionLocalProvider(LocalBarRoom provides room) {
            content(rail) { if (!rail) Bar(tabs.travel, look, under, it, onGo) }
        }
        if (rail) {
            val away: (Int) -> Int = { if (direction == LayoutDirection.Rtl) it else -it }
            AnimatedVisibility(
                !whole,
                enter = slideInHorizontally(tween(IN_MS, easing = Out), away),
                exit = slideOutHorizontally(tween(OUT_MS, easing = Out), away),
            ) {
                Bar(tabs.travel, look, under, onGo = onGo)
            }
        }
    }
}

/** How long the rail takes to come back, and to leave. */
private const val IN_MS = 220
private const val OUT_MS = 120

/** Keeps a page beside the rail, where there is one. */
@Composable
internal fun Modifier.besideRail(): Modifier {
    val rail = LocalBarRoom.current.rail
    if (rail == 0.dp) return this
    return padding(start = rail).consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.Start))
}

/**
 * The app's pages next to each other. A swipe leads to the next one, and whatever a page keeps to itself,
 * like the trackpad, stays with it. Only those in sight are there for a finger or a screen reader.
 */
@Composable
internal fun Strip(tabs: Tabs, rail: Boolean, page: @Composable (Tab) -> Unit) {
    val travel = tabs.travel
    val scope = rememberCoroutineScope()
    val view = LocalView.current
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    var width by remember { mutableIntStateOf(1) }
    val drag = rememberDraggableState { travel.drag(-it / width) }
    // The page the person sees comes first, and the others are ready before they are asked for.
    var made by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) {
        while (made < Tab.entries.size) {
            repeat(2) { withFrameNanos {} }
            made++
        }
    }
    BackHandler(tabs.current != Tab.HOME) { tabs.go(Tab.HOME) }
    // A page ends where the bar begins: what the bar hides would still be there for a screen reader.
    val bar = PaddingValues(bottom = LocalBarRoom.current.bar)
    Layout(
        content = {
            Tab.entries.forEach { tab -> Box { if (tab.ordinal < made || tab.ordinal in travel.shown) page(tab) } }
        },
        modifier = Modifier
            .fillMaxSize()
            .padding(bar)
            .consumeWindowInsets(bar)
            .onSizeChanged { width = it.width.coerceAtLeast(1) }
            .draggable(
                drag,
                Orientation.Horizontal,
                enabled = !rail,
                reverseDirection = rtl,
                onDragStarted = {
                    travel.calm = !ValueAnimator.areAnimatorsEnabled()
                    travel.hold(scope)
                },
                onDragStopped = { speed -> if (travel.letGo(-speed / width)) view.tick() },
            ),
    ) { all, constraints ->
        val pages = all.map { it.measure(constraints) }
        layout(constraints.maxWidth, constraints.maxHeight) {
            pages.forEachIndexed { index, placeable ->
                if (index in travel.shown) {
                    placeable.placeWithLayer(0, 0) {
                        val offset = travel.offset(index)
                        if (rail) translationY = offset * RISE.toPx() else translationX = offset * size.width * if (rtl) -1 else 1
                        // Pages that lie over each other are never both to be read.
                        alpha = travel.alpha(index, if (rail) 2f else 0.85f)
                    }
                }
            }
        }
    }
}
