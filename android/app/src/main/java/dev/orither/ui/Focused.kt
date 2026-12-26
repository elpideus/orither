package dev.orither.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp

/** The widest that something to read on its own gets. */
private val READING = 520.dp

/** From this width on a low window has the picture and the words next to each other. */
private const val BESIDE = 560

/** Whether a [Focused] screen has its words and its buttons next to each other. */
@Composable
private fun besideEachOther(): Boolean = lowScreen() && LocalConfiguration.current.screenWidthDp >= BESIDE

/** Whether it has its picture there too. Large words need the room themselves. */
@Composable
internal fun pictureBeside(): Boolean = besideEachOther() && !largeText()

/**
 * A screen with something to read and its buttons held in reach of a thumb: at the bottom, or in a window on
 * its side at the end. There the [picture] stands beside the words ([pictureBeside]); elsewhere the [content] has it.
 */
@Composable
internal fun Focused(
    modifier: Modifier = Modifier,
    scroll: ScrollState = rememberScrollState(),
    top: @Composable () -> Unit = {},
    picture: @Composable (() -> Unit)? = null,
    bottom: @Composable () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val beside = besideEachOther()
    Scaffold(
        modifier,
        containerColor = MaterialTheme.colorScheme.page,
        contentWindowInsets = WindowInsets.safeDrawing,
        topBar = {
            Box(
                Modifier
                    .fillMaxWidth()
                    .background(MaterialTheme.colorScheme.page)
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)),
            ) { top() }
        },
        bottomBar = {
            // In a low window the buttons scroll with the rest, which would have no room left.
            if (!lowScreen()) {
                FocusedButtons(
                    Modifier
                        .background(MaterialTheme.colorScheme.page)
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal)),
                    bottom,
                )
            }
        },
    ) { inner ->
        if (beside) {
            Row(Modifier.fillMaxSize().padding(inner).padding(horizontal = 24.dp).padding(bottom = 12.dp), Arrangement.spacedBy(32.dp), Alignment.CenterVertically) {
                val words: @Composable (Modifier) -> Unit = {
                    Column(it.goesOn(scroll).verticalScroll(scroll).padding(vertical = 8.dp), Arrangement.spacedBy(12.dp), content = content)
                }
                if (picture != null && pictureBeside()) {
                    Box(Modifier.weight(1f).fillMaxHeight(), Alignment.Center) { picture() }
                    Column(Modifier.weight(1f).fillMaxHeight(), Arrangement.spacedBy(8.dp, Alignment.CenterVertically)) {
                        words(Modifier.weight(1f, fill = false).fillMaxWidth())
                        Buttons(paired = true, buttons = bottom)
                    }
                } else {
                    words(Modifier.weight(3f).fillMaxHeight())
                    Buttons(Modifier.weight(2f), buttons = bottom)
                }
            }
        } else {
            Column(
                Modifier.fillMaxSize().clearOfButtons().verticalScroll(scroll).padding(inner),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Column(Modifier.widthIn(max = READING).fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp), Arrangement.spacedBy(16.dp), content = content)
                if (lowScreen()) FocusedButtons(Modifier, bottom)
            }
        }
    }
}

/** Fades out at the bottom while there is more to read further down. */
@Composable
private fun Modifier.goesOn(scroll: ScrollState): Modifier {
    val page = MaterialTheme.colorScheme.page
    return drawWithContent {
        drawContent()
        val fade = FADE.toPx()
        val more = ((scroll.maxValue - scroll.value) / fade).coerceIn(0f, 1f)
        if (more > 0) drawRect(Brush.verticalGradient(listOf(page.copy(alpha = 0f), page), size.height - fade, size.height), Offset(0f, size.height - fade), alpha = more)
    }
}

private val FADE = 28.dp

@Composable
private fun FocusedButtons(modifier: Modifier, buttons: @Composable () -> Unit) {
    Box(modifier.fillMaxWidth(), Alignment.Center) {
        Buttons(Modifier.widthIn(max = READING).padding(horizontal = 24.dp, vertical = 12.dp), buttons = buttons)
    }
}

/** The [buttons] under each other. [paired] ones save height: the last two are in one row, the one that leads on at its end. */
@Composable
private fun Buttons(modifier: Modifier = Modifier, paired: Boolean = false, buttons: @Composable () -> Unit) {
    Layout(buttons, modifier) { all, constraints ->
        val gap = 8.dp.roundToPx()
        val whole = constraints.maxWidth
        val rows = if (paired && all.size > 1) all.dropLast(2).map { listOf(it) } + listOf(all.takeLast(2).reversed()) else all.map { listOf(it) }
        val placed = rows.map { row ->
            val width = (whole - gap * (row.size - 1)) / row.size
            row.map { it.measure(Constraints(minWidth = if (row.size > 1) width else 0, maxWidth = width)) }
        }
        val heights = placed.map { row -> row.maxOf { it.height } }
        layout(whole, heights.sum() + gap * maxOf(0, rows.size - 1)) {
            var y = 0
            placed.forEachIndexed { index, row ->
                val width = row.sumOf { it.width } + gap * (row.size - 1)
                var x = (whole - width) / 2
                row.forEach {
                    it.placeRelative(x, y + (heights[index] - it.height) / 2)
                    x += it.width + gap
                }
                y += heights[index] + gap
            }
        }
    }
}
