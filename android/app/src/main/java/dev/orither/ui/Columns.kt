package dev.orither.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.DpOffset
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.layout.AlignmentLine
import androidx.compose.ui.layout.HorizontalAlignmentLine
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.filterNotNull

/** The widest a column of reading gets on a tablet. */
private val ColumnWidth = 600.dp

/** Between two columns, and between what stands under each other in one. */
private val Between = 24.dp
internal val Under = 12.dp

/** With this much room for its words a page has two columns: in a window on its side sooner, where there is little height to use. */
private val TWO_COLUMNS = 640.dp
private val TWO_COLUMNS_LOW = 500.dp

/** What a page consists of, in the order it is read. */
internal class Sections {
    /** With room for two columns, one that is [beside] stands in the second. One that [fills] takes the height that is left. */
    internal class Section(val beside: Boolean, val fills: Boolean, val content: @Composable ColumnScope.() -> Unit)

    internal val all = mutableListOf<Section>()

    fun section(beside: Boolean = false, fills: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
        all += Section(beside, fills, content)
    }
}

/** Where a heading ends, so that what is under it lines up with what is beside it. */
private val HeadingEnd = HorizontalAlignmentLine(::min)

internal fun Modifier.endsHeading() = layout { heading, constraints ->
    val placeable = heading.measure(constraints)
    layout(placeable.width, placeable.height, mapOf(HeadingEnd to placeable.height)) { placeable.place(0, 0) }
}

/**
 * The [title] and the [sections] of a page that [scroll]s, in one column or in two. They are the same ones
 * either way, so nothing in them starts over when the phone is turned, and what was at the top stays there.
 * [height] is what the page has without scrolling. As the page opens they [enter] from so far away.
 */
@Composable
internal fun Columns(
    scroll: ScrollState,
    modifier: Modifier = Modifier,
    height: Dp = 0.dp,
    apart: Dp = Under,
    title: (@Composable () -> Unit)? = null,
    enter: DpOffset = RISES,
    sections: Sections.() -> Unit,
) {
    val all = Sections().apply(sections).all
    val low = lowScreen()
    val kept = remember(scroll) { KeptPlace() }
    val glides = rememberGlides()
    // Once: not again as the phone turns, nor on the way back to this page.
    var entered by rememberSaveable { mutableStateOf(false) }
    val enters = remember { !entered }
    LaunchedEffect(Unit) { entered = true }
    LaunchedEffect(kept) {
        snapshotFlow { kept.goal }.filterNotNull().collect {
            scroll.scrollTo(it.at)
            kept.arrived(scroll.value)
        }
    }
    Layout(
        content = {
            title?.let { Column { it() } }
            all.forEachIndexed { index, section ->
                key(index) { Column(Modifier.layoutId(section), Arrangement.spacedBy(apart), content = section.content) }
            }
        },
        modifier = modifier,
    ) { measurables, constraints ->
        val heading = measurables.first().takeIf { title != null }
        val parts = if (title == null) measurables else measurables.drop(1)
        val whole = constraints.maxWidth
        val large = fontScale.coerceIn(1f, LARGE_TEXT)
        val two = whole >= ((if (low) TWO_COLUMNS_LOW else TWO_COLUMNS) * large).roundToPx() && all.any { it.beside }
        val between = Between.roundToPx()
        val under = apart.roundToPx()
        val width = min((ColumnWidth * large).roundToPx(), if (two) (whole - between) / 2 else whole)
        val left = (whole - if (two) 2 * width + between else width) / 2
        val exact = Constraints(minWidth = width, maxWidth = width)

        val top = heading?.measure(exact)
        val placed = parts.map { if ((it.layoutId as Sections.Section).fills) null else it.measure(exact) }.toMutableList()
        fun isSecond(index: Int) = two && all[index].beside
        parts.forEachIndexed { index, part ->
            if (placed[index] != null) return@forEachIndexed
            val others = placed.filterIndexed { other, it -> it != null && it.height > 0 && isSecond(other) == isSecond(index) }.sumOf { it!!.height + under }
            val rest = height.roundToPx() - (top?.height ?: 0) - others
            placed[index] = part.measure(exact.copy(minHeight = 0, maxHeight = Constraints.Infinity).let {
                val tall = max(rest, part.minIntrinsicHeight(width))
                it.copy(minHeight = tall, maxHeight = tall)
            })
        }
        val made = placed.map { it!! }

        // What the first section of each column has over its card.
        fun over(second: Boolean): Int {
            val first = made.filterIndexed { index, it -> it.height > 0 && isSecond(index) == second }.firstOrNull() ?: return 0
            return first[HeadingEnd].takeIf { it != AlignmentLine.Unspecified && it <= HEADING.roundToPx() * fontScale } ?: 0
        }
        val title = top?.height ?: 0
        val lines = if (two) max(title + over(false), over(true)) else 0
        val ends = intArrayOf(if (two) lines - over(false) else title, if (two) lines - over(true) else 0)
        val tops = IntArray(made.size)
        made.forEachIndexed { index, it ->
            val column = if (isSecond(index)) 1 else 0
            tops[index] = ends[column]
            if (it.height > 0) ends[column] += it.height + under
        }
        kept.laidOut(whole, Snapshot.withoutReadObservation { scroll.value }, tops, IntArray(made.size) { made[it].height }) { !isSecond(it) }
        layout(whole, max(max(ends[0], ends[1]) - under, constraints.minHeight)) {
            top?.placeRelative(left, 0)
            val there = made.indices.filter { made[it].height > 0 }
            glides.begin(whole, there, if (enters) IntOffset(enter.x.roundToPx() * if (layoutDirection == LayoutDirection.Rtl) -1 else 1, enter.y.roundToPx()) else null)
            there.forEach { index ->
                val glide = glides.place(index, tops[index])
                // What glides comes out from under what stands above it, and not over it.
                made[index].placeRelativeWithLayer(if (isSecond(index)) left + width + between else left, tops[index], -index.toFloat()) { at(glide) }
            }
        }
    }
}

/** How the sections come in: from below as the app opens, and from the side that led to a page. */
internal val RISES = DpOffset(0.dp, 40.dp)
internal val FOLLOWS = DpOffset(56.dp, 0.dp)

/** More than a heading takes, at the usual size of text. */
private val HEADING = 48.dp

/** Which part of the page is at the top of the screen, so that it is there again once the page has another width. */
internal class KeptPlace {
    private var width = 0
    private var tops = IntArray(0)
    private var heights = IntArray(0)
    private var column = emptyList<Int>()

    /** The section that was at the top as the width changed, and how much of it was past. */
    private var top: Pair<Int, Float>? = null

    /** Where the page is since then. While it still is, nobody has scrolled it. Null until it got there. */
    private var since: Int? = null

    /** Where the page has to scroll to. The same place twice is two of them. */
    class Goal(val at: Int)

    var goal by mutableStateOf<Goal?>(null)
        private set

    /** The sections are now at [tops], with the page scrolled by [scrolled] until then. [leads] are those that count for the place. */
    fun laidOut(width: Int, scrolled: Int, tops: IntArray, heights: IntArray, leads: (Int) -> Boolean) {
        if (this.width != 0 && this.width != width && this.tops.size == tops.size) {
            // A turn can come in several steps, and there and back is where it was.
            val waits = goal != null && since == null
            if (!waits && since != scrolled) top = topAt(scrolled)
            top?.let { (section, part) ->
                since = null
                goal = Goal(tops[section] + (part * heights[section]).roundToInt())
            }
        }
        this.width = width
        this.tops = tops
        this.heights = heights
        column = tops.indices.filter(leads)
    }

    private fun topAt(scrolled: Int): Pair<Int, Float>? {
        val section = column.lastOrNull { tops[it] <= scrolled && heights[it] > 0 } ?: return null
        return section to ((scrolled - tops[section]).toFloat() / heights[section]).coerceIn(0f, 1f)
    }

    /** The page is where it was to go, or as near as it can. */
    fun arrived(at: Int) {
        since = at
    }
}
