package dev.orither.ui

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.CacheDrawScope
import androidx.compose.ui.draw.DrawResult
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.orither.R
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** The app's pages, in the order they lie next to each other. */
internal enum class Tab(@param:StringRes val title: Int, @param:DrawableRes val icon: Int) {
    HOME(R.string.tab_home, R.drawable.ic_house),
    CONTROL(R.string.tab_control, R.drawable.ic_pointer),
    SEND(R.string.tab_send, R.drawable.ic_send),
    SETTINGS(R.string.settings, R.drawable.ic_settings),
}

/** How far the bump stands out over the bar's edge when it is at rest, and how far each foot is from its middle. */
internal val BUMP = 22.dp
private val FOOT = 46.dp

/** Room over the edge for the bump and its line. */
private val ABOVE = 27.dp
private val DISC = 44.dp
private val ICON = 24.dp

/** From this far away the bump begins to lift an icon. */
private val REACH = 58.dp

/** The space at either end of the bar, so that the bump at the first page still has its foot on it. */
private val ENDS = 14.dp

/** The most a rail gives one page, how far under the middle of an icon its word begins, and what keeps two pages apart. */
private val PITCH = 88.dp
private val UNDER_ICON = 26.dp
private val APART = 4.dp

/** The least that a rail gives one page, with its icon alone. */
private val ICON_ONLY = 48.dp

/** The narrowest a rail is, and how deep the disc lies in the bump on one. */
private val SLIM = 72.dp
private val AT_EDGE = 11.dp

/** Where things are, counted from the bar's edge into it. */
private class Depths(val icon: Dp, val lift: Dp, val label: Dp)

private val BAR = Depths(icon = 24.dp, lift = 15.dp, label = 36.dp)

/** On a rail all of it is along the middle, however wide the words make it. */
private fun railDepths(side: Dp) = Depths(icon = side / 2, lift = side / 2 - AT_EDGE, label = side / 2)

/** Where a rail puts the pages: [top] is over the first of them, and each has [pitch]. */
internal class RailPlaces(val top: Dp, val pitch: Dp)

/** The words of the bar, all as large as the longest of them can be. A rail without the height for them has none, and its own [places]. */
internal class BarLook(val labels: List<TextLayoutResult>, val places: RailPlaces?, density: Density) {
    private val tallest = with(density) { (labels.maxOfOrNull { it.size.height } ?: 0).toDp() }
    private val widest = with(density) { (labels.maxOfOrNull { it.size.width } ?: 0).toDp() }

    /** How far over the middle of its button on a rail an icon is, so that icon and word together are in the middle. */
    val raised: Dp = if (labels.isEmpty()) 0.dp else (UNDER_ICON + tallest - DISC / 2) / 2

    /** What the bar takes from the page, with the room its bump needs, but not what the system's own bar takes. */
    val height: Dp = ABOVE + BAR.label + tallest + 8.dp
    val width: Dp = ABOVE + maxOf(SLIM, widest + 16.dp)

    /** What a page keeps free. The bump lies over it. */
    val room: Dp = height - ABOVE
    val side: Dp = width - ABOVE
}

/** The bar's look, where it is [length] long and the first [top] and the last [bottom] of that are not for its pages. */
@Composable
internal fun rememberBarLook(rail: Boolean, length: Dp, top: Dp = 0.dp, bottom: Dp = 0.dp): BarLook {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val style = MaterialTheme.typography.labelMedium
    val words = Tab.entries.map { stringResource(it.title) }
    return remember(words, density, style, rail, length, top, bottom) {
        fun measure(size: Float) = words.map { measurer.measure(it, style.copy(fontSize = style.fontSize * size, lineHeight = style.lineHeight * size), maxLines = 1) }
        val whole = measure(1f)
        if (rail) {
            val space = length - top - bottom
            val pitch = (space / words.size).coerceIn(ICON_ONLY, PITCH)
            val room = with(density) { (pitch - DISC / 2 - UNDER_ICON - APART).toPx() }
            val fits = min(1f, room / whole.maxOf { it.size.height })
            val labels = if (fits < READABLE) emptyList() else if (fits < 1) measure(fits) else whole
            BarLook(labels, RailPlaces(top + (space - pitch * words.size).coerceAtLeast(0.dp) / 2, pitch), density)
        } else {
            val room = with(density) { (length - ENDS * 2).toPx() / words.size - 6.dp.toPx() }
            val fits = min(1f, room / whole.maxOf { it.size.width })
            BarLook(if (fits < 1) measure(fits) else whole, null, density)
        }
    }
}

/** A word is not made smaller than this part of its size: then a rail has the icons alone, whose names a screen reader still says. */
private const val READABLE = 0.8f

/**
 * The bar with the app's pages, along the bottom or, as a rail, down the side. Its edge rises over the
 * page the person is on, and that bump goes along with them ([Travel]). It reaches under the system's
 * own bar, which takes [under].
 */
@Composable
internal fun Bar(travel: Travel, look: BarLook, under: Dp, modifier: Modifier = Modifier, onGo: (Tab) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val colors = BarColors(scheme.card, scheme.rim, scheme.surfaceBright, scheme.primary, scheme.onPrimary, scheme.onSurfaceVariant, scheme.onSurface)
    // A painter keeps the last colour it drew, so the two colours of an icon have one each.
    val plain = Tab.entries.map { painterResource(it.icon) }
    val lit = Tab.entries.map { painterResource(it.icon) }
    // What no page's button covers is still the bar, and not the page under it.
    val solid = Modifier.pointerInput(Unit) {}
    val touches = Tab.entries.map { remember { MutableInteractionSource() } }
    val touched = touches.map { touchOf(it) }
    val drawn = Modifier.drawWithCache { bar(travel, look, colors, plain, lit, touched) }
    val places = look.places
    if (places != null) {
        Box(modifier.fillMaxHeight().width(look.width + under).then(drawn)) {
            Column(Modifier.width(look.side + under).then(solid).fillMaxHeight().padding(start = under, top = places.top).selectableGroup()) {
                Tab.entries.forEach { Target(it, it.ordinal == travel.current, touches[it.ordinal], Modifier.height(places.pitch).fillMaxWidth(), onGo) }
            }
        }
    } else {
        Box(modifier.fillMaxWidth().height(look.height + under).then(drawn)) {
            Row(Modifier.padding(top = ABOVE - 7.dp).then(solid).fillMaxWidth().fillMaxHeight().padding(horizontal = ENDS).padding(bottom = under).selectableGroup()) {
                Tab.entries.forEach { Target(it, it.ordinal == travel.current, touches[it.ordinal], Modifier.weight(1f).fillMaxHeight(), onGo) }
            }
        }
    }
}

/** From 0 to 1, how much a page's button shows that a finger or the keyboard is on it: at once, and then it fades. */
@Composable
private fun touchOf(touches: MutableInteractionSource): State<Float> {
    val pressed by touches.collectIsPressedAsState()
    val focused by touches.collectIsFocusedAsState()
    val on = pressed || focused
    return animateFloatAsState(if (on) 1f else 0f, if (on) snap() else tween(200), label = "touch")
}

@Composable
private fun Target(tab: Tab, selected: Boolean, touch: MutableInteractionSource, modifier: Modifier, onGo: (Tab) -> Unit) {
    val name = stringResource(tab.title)
    Box(
        modifier
            .selectable(selected, touch, indication = null, role = Role.Tab) { onGo(tab) }
            .semantics { contentDescription = name },
    )
}

private class BarColors(val bar: Color, val rim: Color, val touched: Color, val disc: Color, val onDisc: Color, val dim: Color, val text: Color)

/** The bump between its feet, whose middles are at [left] and [right] along the edge: the longer it is, the lower. */
internal class Bump(left: Float, right: Float, density: Density) {
    private val foot = with(density) { FOOT.toPx() }
    val from = left - foot
    val to = right + foot
    val middle = (from + to) / 2
    private val part = max(0.5f, 2 * foot / (to - from))
    val height = with(density) { BUMP.toPx() } * part

    /** The disc in it, which stretches along and stays inside. */
    val discLength = with(density) { DISC.toPx() } + (to - from - 2 * foot) * 0.42f
    val discDepth = with(density) { DISC.toPx() } * (0.62f + 0.38f * part)

    /** How much deeper the disc lies than at rest. */
    val sunk = (with(density) { BUMP.toPx() } - height) * 0.55f

    /** From 0 to 1, how much of the way up an icon at [along] is. */
    fun lifts(along: Float, reach: Float): Float {
        val near = max(0f, 1 - abs(middle - along) / reach)
        return near * near * (3 - 2 * near)
    }
}

/** Draws all of the bar. What moves is read in here only, so that a frame of it is a new drawing and no more. */
private fun CacheDrawScope.bar(travel: Travel, look: BarLook, colors: BarColors, plain: List<Painter>, lit: List<Painter>, touched: List<State<Float>>): DrawResult {
    val rtl = layoutDirection == LayoutDirection.Rtl
    val places = look.places
    val rail = places != null
    val depths = if (rail) railDepths(look.side) else BAR
    val length = if (rail) size.height else size.width
    val pitch = places?.pitch?.toPx() ?: ((length - 2 * ENDS.toPx()) / plain.size)
    val start = places?.run { top - look.raised }?.toPx() ?: ENDS.toPx()
    val above = ABOVE.toPx()

    /** From along the edge and into the bar to a place on the screen. */
    fun at(along: Float, deep: Float): Offset = when {
        !rail -> Offset(if (rtl) size.width - along else along, above + deep)
        rtl -> Offset(above + deep, along)
        else -> Offset(size.width - above - deep, along)
    }

    fun place(page: Float) = start + pitch * (page + 0.5f)

    val edge = Path()
    val disc = Path()
    val shoulder = 20.dp.toPx()
    val foot = FOOT.toPx()
    val icon = ICON.toPx()
    val reach = min(REACH.toPx(), pitch)
    val line = Stroke(1.dp.toPx())
    return onDrawBehind {
        val bump = Bump(place(travel.left), place(travel.right), this)
        edge.apply {
            rewind()
            fun line(along: Float, deep: Float) = at(along, deep).let { lineTo(it.x, it.y) }
            fun curve(along1: Float, deep1: Float, along2: Float, deep2: Float, along3: Float, deep3: Float) {
                val (x1, y1) = at(along1, deep1)
                val (x2, y2) = at(along2, deep2)
                val (x3, y3) = at(along3, deep3)
                cubicTo(x1, y1, x2, y2, x3, y3)
            }
            val outside = 2 * line.width
            val deepest = max(size.width, size.height)
            at(-outside, 0f).let { moveTo(it.x, it.y) }
            line(bump.from, 0f)
            curve(bump.from + shoulder, 0f, bump.from + shoulder, -bump.height, bump.from + foot, -bump.height)
            line(bump.to - foot, -bump.height)
            curve(bump.to - shoulder, -bump.height, bump.to - shoulder, 0f, bump.to, 0f)
            line(length + outside, 0f)
            line(length + outside, deepest)
            line(-outside, deepest)
            close()
        }
        drawPath(edge, colors.bar)
        drawPath(edge, colors.rim, style = line)

        touched.forEachIndexed { page, touch ->
            if (touch.value > 0) drawCircle(colors.touched, 30.dp.toPx(), at(place(page.toFloat()), depths.icon.toPx() + 6.dp.toPx()), alpha = touch.value)
        }

        val middle = depths.icon.toPx() - depths.lift.toPx() + bump.sunk
        val corner = at(bump.middle - bump.discLength / 2, middle - bump.discDepth / 2)
        val across = at(bump.middle + bump.discLength / 2, middle + bump.discDepth / 2)
        disc.rewind()
        disc.addRoundRect(RoundRect(Rect(min(corner.x, across.x), min(corner.y, across.y), max(corner.x, across.x), max(corner.y, across.y)), CornerRadius(bump.discDepth / 2)))
        drawPath(disc, colors.disc)

        fun icons(painters: List<Painter>, color: Color) = painters.forEachIndexed { page, painter ->
            val along = place(page.toFloat())
            val (x, y) = at(along, depths.icon.toPx() - depths.lift.toPx() * bump.lifts(along, reach))
            translate(x - icon / 2, y - icon / 2) { with(painter) { draw(Size(icon, icon), colorFilter = ColorFilter.tint(color)) } }
        }
        // Where the disc covers an icon it has the disc's colour, to the pixel.
        icons(plain, colors.dim)
        clipPath(disc) {
            drawPath(disc, colors.disc)
            icons(lit, colors.onDisc)
        }

        val position = travel.position
        look.labels.forEachIndexed { page, label ->
            val along = place(page.toFloat())
            val on = ((0.6f - abs(position - page)) / 0.2f).coerceIn(0f, 1f)
            val corner = if (rail) at(along + UNDER_ICON.toPx(), depths.label.toPx()) - Offset(label.size.width / 2f, 0f)
            else at(along, depths.label.toPx()) - Offset(label.size.width / 2f, 0f)
            drawText(label, lerp(colors.dim, colors.text, on), corner)
        }
    }
}
