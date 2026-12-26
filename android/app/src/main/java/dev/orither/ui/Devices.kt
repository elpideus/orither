package dev.orither.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.drawable.Drawable
import androidx.annotation.DrawableRes
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import dev.orither.feature.devices.Colour
import dev.orither.feature.devices.Computers
import dev.orither.feature.devices.Form
import dev.orither.feature.devices.Known
import dev.orither.feature.devices.Look
import dev.orither.feature.devices.Looks
import dev.orither.feature.devices.look
import dev.orither.link.Peer
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/** The drawings are laid out on a square of so many units. */
private const val GRID = 48f

/** From here on a screen has something on it. */
private val LARGE = 44.dp

/** A picture of the person's own has corners round by so much of its side. */
internal const val OWN_CORNER = 0.2f

/** What a drawing is painted with. [ink] is for what stands on its screen. */
internal class DeviceColours(val edge: Color, val body: Color, val glass: Color, val hill: Color, val off: Color, val ink: Color)

/** How light a colour is, how strong, and which, as the computer has them in `devices.css`. */
private class Paint(val hue: Float, val strength: Float = 1f, val metal: Float = 0.7f)

private val paints = mapOf(
    Colour.GRAPHITE to Paint(0f, 0f, 0.56f),
    Colour.SILVER to Paint(0f, 0f, 0.86f),
    Colour.SAND to Paint(80f),
    Colour.ROSE to Paint(12f),
    Colour.VIOLET to Paint(300f),
    Colour.BLUE to Paint(250f),
    Colour.TEAL to Paint(195f),
    Colour.GREEN to Paint(150f),
)

private fun oklch(light: Float, chroma: Float, hue: Float): Color =
    (hue * PI.toFloat() / 180).let { Color(light, chroma * cos(it), chroma * sin(it), 1f, ColorSpaces.Oklab) }

/** One colour for choosing it. */
internal fun swatch(colour: Colour): Color = paints.getValue(colour).run { oklch(metal, 0.12f * strength, hue) }

@Composable
internal fun deviceColours(colour: Colour?): DeviceColours {
    val scheme = MaterialTheme.colorScheme
    val (page, text) = scheme.page to scheme.onSurface
    val dark = page.luminance() < 0.5f
    return remember(colour, scheme.primary, page, text) {
        val paint = colour?.let(paints::getValue)
        val tone = paint?.run { oklch(if (dark) 0.74f else 0.56f, 0.12f * strength, hue) } ?: scheme.primary
        val metal = paint?.run { if (dark) metal else metal - 0.16f }
        DeviceColours(
            edge = if (metal == null) lerp(page, text, if (dark) 0.58f else 0.62f) else oklch(metal, 0.08f * paint.strength, paint.hue),
            body = if (metal == null) lerp(page, text, if (dark) 0.26f else 0.24f) else oklch(metal + if (dark) -0.26f else 0.26f, 0.05f * paint.strength, paint.hue),
            glass = if (dark) lerp(Color(0xFF121212), tone, 0.32f) else lerp(Color.White, tone, 0.26f),
            hill = if (dark) lerp(Color(0xFF181818), tone, 0.52f) else lerp(Color.White, tone, 0.46f),
            off = if (dark) Color(0xFF0F0F0F) else Color(0xFFD6D6D6),
            ink = if (dark) Color.White else Color(0xFF1B1B1B),
        )
    }
}

/** Where the pictures come from. Null outside a stage: then it is what this phone keeps. */
internal val LocalLooks = staticCompositionLocalOf<Looks?> { null }

@Composable
internal fun looks(): Looks = LocalLooks.current ?: Computers.of(LocalContext.current)

/** A linked computer as it looks. Its screen is lit while it is connected. */
@Composable
internal fun ComputerPicture(computer: Peer, size: Dp, modifier: Modifier = Modifier) {
    val known by looks().all.collectAsState()
    LookPicture((known[computer.id] ?: Known()).look, size, modifier, computer.online)
}

@Composable
internal fun LookPicture(look: Look, size: Dp, modifier: Modifier = Modifier, on: Boolean = true) {
    val context = LocalContext.current
    val looks = looks()
    val lit by animateFloatAsState(if (on) 1f else 0f, label = "lit")
    val colours = deviceColours(look.colour)
    val own = remember(look.picture) { look.picture?.let(looks::picture)?.asImageBitmap() }
    val mark = remember(look) { markOf(look)?.let { context.markFrom(it) } }
    Canvas(modifier.size(size)) {
        if (own == null) {
            drawComputer(look.form, colours, lit, mark)
        } else {
            val whole = Path().apply { addRoundRect(RoundRect(Rect(Offset.Zero, this@Canvas.size), CornerRadius(OWN_CORNER * this@Canvas.size.width))) }
            clipPath(whole) {
                drawImage(own, dstOffset = IntOffset.Zero, dstSize = IntSize(this.size.width.roundToInt(), this.size.height.roundToInt()), alpha = 0.5f + lit / 2)
            }
        }
    }
}

private fun Context.markFrom(@DrawableRes mark: Int): Drawable? = getDrawable(mark)?.mutate()

/**
 * [computer] for where Android shows a picture of it itself, `px` wide and high on a clear ground: on
 * [ground], which is dark or strong, everything is light.
 */
internal fun computerBitmap(context: Context, computer: String, px: Int, ground: Color): Bitmap {
    val look = (Computers.of(context).all.value[computer] ?: Known()).look
    val picture = createBitmap(px, px)
    look.picture?.let(Computers.of(context)::picture)?.let { own ->
        android.graphics.Canvas(picture).drawBitmap(own, null, android.graphics.Rect(0, 0, px, px), android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG))
        return picture
    }
    val white = Color.White
    val colours = DeviceColours(edge = white, body = lerp(ground, white, 0.7f), glass = lerp(ground, Color.Black, 0.35f), hill = lerp(ground, Color.Black, 0.12f), off = ground, ink = white)
    CanvasDrawScope().draw(Density(context), LayoutDirection.Ltr, Canvas(picture.asImageBitmap()), Size(px.toFloat(), px.toFloat())) {
        drawComputer(look.form, colours, 1f, markOf(look)?.let { context.markFrom(it) })
    }
    return picture
}

/** A computer of [form] in the whole square, its screen lit by so much. */
internal fun DrawScope.drawComputer(form: Form, colours: DeviceColours, lit: Float, mark: Drawable?) {
    val unit = size.minDimension / GRID
    val hair = max(1f, (0.75.dp.toPx()).roundToInt().toFloat())

    /** Every edge on a whole pixel, so that it is crisp however small. */
    fun rect(x: Float, y: Float, width: Float, height: Float): Rect {
        val (left, top) = (x * unit).roundToInt().toFloat() to (y * unit).roundToInt().toFloat()
        return Rect(left, top, max(left + 1, ((x + width) * unit).roundToInt().toFloat()), max(top + 1, ((y + height) * unit).roundToInt().toFloat()))
    }

    fun fill(at: Rect, radius: Float, colour: Color) = drawRoundRect(colour, at.topLeft, at.size, CornerRadius(min(radius, at.minDimension / 2)))

    /** Something with an edge that is seen on every ground. */
    fun case(x: Float, y: Float, width: Float, height: Float, radius: Float): Rect = rect(x, y, width, height).also {
        fill(it, radius * unit, colours.edge)
        fill(it.deflate(hair), radius * unit - hair, colours.body)
    }

    fun screen(x: Float, y: Float, width: Float, height: Float, radius: Float) {
        val at = rect(x, y, width, height)
        fill(at, radius * unit, lerp(colours.off, colours.glass, lit))
        if (size.minDimension < LARGE.toPx()) {
            // Too small for more, unless the sign can still be told.
            mark?.let { sign(it, at, colours.ink, lit) }
            return
        }
        clipPath(Path().apply { addRoundRect(RoundRect(at, CornerRadius(radius * unit))) }) {
            drawCircle(colours.hill.copy(alpha = lit), at.height * 0.86f, Offset(at.left + at.width * 0.94f, at.top + at.height * 1.18f))
        }
        mark?.let { sign(it, at, colours.ink, lit) }
    }

    /** A screen on its foot, as wide as leaves room for what stands beside it. */
    fun monitor() {
        fill(rect(17f, 29f, 4f, 8f), 0f, colours.edge)
        fill(rect(12f, 36f, 14f, 2f), unit, colours.edge)
        case(2f, 8f, 34f, 23f, 2.2f)
        screen(3.6f, 9.6f, 30.8f, 19.8f, 1f)
    }

    fun light(x: Float, y: Float) = drawCircle(lerp(colours.edge, colours.hill, lit), max(1f, 0.75f * unit), Offset(x * unit, y * unit))

    when (form) {
        Form.DESKTOP -> {
            monitor()
            case(37.6f, 8f, 8.6f, 30f, 1.6f)
            fill(rect(39.8f, 11.4f, 4.2f, 1f), 0f, colours.edge)
            fill(rect(39.8f, 13.6f, 4.2f, 1f), 0f, colours.edge)
            light(41.9f, 34.2f)
        }
        Form.MINI -> {
            monitor()
            case(33.4f, 30.4f, 12.8f, 7.6f, 1.8f)
            light(42.6f, 34.2f)
        }
        Form.LAPTOP -> {
            case(6f, 8.4f, 36f, 26.4f, 2.6f)
            screen(7.6f, 10f, 32.8f, 22f, 1.2f)
            val base = rect(1.6f, 34f, 44.8f, 4f)
            drawPath(Path().apply { addRoundRect(RoundRect(base, CornerRadius(hair), CornerRadius(hair), CornerRadius(2.4f * unit), CornerRadius(2.4f * unit))) }, colours.edge)
            fill(rect(19.6f, 34f, 8.8f, 1.2f), 0.5f * unit, colours.body)
        }
        Form.ALL_IN_ONE -> {
            fill(rect(20f, 35f, 8f, 6f), 0f, colours.edge)
            fill(rect(14f, 39.6f, 20f, 2f), unit, colours.edge)
            case(3.6f, 6f, 40.8f, 30.4f, 2.4f)
            screen(5.2f, 7.6f, 37.6f, 23.4f, 1.2f)
        }
        Form.TABLET -> {
            case(3f, 9f, 42f, 30f, 3.6f)
            screen(5.4f, 11.4f, 37.2f, 25.2f, 1.6f)
        }
        Form.VIRTUAL -> {
            case(4f, 7f, 40f, 34f, 3f)
            for (dot in 0..2) drawCircle(colours.edge, max(1f, 0.8f * unit), Offset((8f + dot * 3) * unit, 10.4f * unit))
            screen(5.6f, 13.6f, 36.8f, 25.8f, 1.6f)
        }
    }
}

/** A word is told by its letters, which are lower than a sign as large. */
private const val WORD = 2.4f

/** A [mark] in the middle of a screen, as large as another however wide it is. Nothing where it could not be told. */
private fun DrawScope.sign(mark: Drawable, screen: Rect, colour: Color, lit: Float) {
    val ratio = mark.intrinsicWidth.toFloat() / mark.intrinsicHeight
    val width = min(screen.height * 0.52f * sqrt(ratio), screen.width * 0.72f)
    val height = width / ratio
    val least = if (ratio > WORD) 5.dp else 7.dp
    if (height < least.toPx()) return
    val (left, top) = screen.center.x - width / 2 to screen.center.y - height / 2
    mark.setTint(colour.copy(alpha = 0.4f + 0.46f * lit).toArgb())
    mark.setBounds(left.roundToInt(), top.roundToInt(), (left + width).roundToInt(), (top + height).roundToInt())
    drawIntoCanvas { mark.draw(it.nativeCanvas) }
}
