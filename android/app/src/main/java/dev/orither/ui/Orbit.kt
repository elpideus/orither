package dev.orither.ui

import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.orither.R
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.launch

/*
 * The arrival: 0 ms the computer comes in from outside, on a round · it fills as it nears · about 700 ms it
 * settles, up and to the right, a little past its place and back · as it settles, one wave leaves the
 * ring and the phone taps back.
 */
private const val SPEED = 140f
private const val FILL_MS = 420
private const val WAVE_AFTER_MS = 460
private const val WAVE_MS = 700
private val Settle = spring<Float>(dampingRatio = 0.72f, stiffness = 60f)

/** Where the computer rests: up and to the right, as in Orither's mark. */
private const val PLACE = -45f
private const val RING = 0.68f

/** This phone, and a computer coming into its orbit: Orither's mark, drawn large, for the one moment in which the two are linked. */
@Composable
internal fun Orbit(size: Dp, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val ground = scheme.page
    val laptop = painterResource(R.drawable.ic_computer)
    val view = LocalView.current
    // Seen once is enough: turning the phone does not play it again.
    var over by rememberSaveable { mutableStateOf(false) }
    val angle = remember { Animatable(if (over) PLACE else PLACE - 200f) }
    val distance = remember { Animatable(if (over) 1f else 1.5f) }
    val filled = remember { Animatable(if (over) 1f else 0f) }
    val wave = remember { Animatable(if (over) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (over) return@LaunchedEffect
        launch { angle.animateTo(PLACE, Settle, initialVelocity = SPEED) }
        launch { distance.animateTo(1f, Settle) }
        launch { filled.animateTo(1f, tween(FILL_MS)) }
        launch { wave.animateTo(1f, tween(WAVE_MS, WAVE_AFTER_MS, LinearOutSlowInEasing)) }
        // The tap comes with the wave, on the same clock.
        Animatable(0f).animateTo(1f, tween(WAVE_AFTER_MS))
        view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK)
        over = true
    }
    Canvas(modifier.size(size)) {
        val middle = Offset(this.size.width / 2, this.size.height / 2)
        val radius = this.size.minDimension / 2
        val ring = radius * RING
        drawCircle(scheme.outlineVariant, ring, middle, style = Stroke(1.5.dp.toPx()))
        if (wave.value < 1f && wave.value > 0f) {
            drawCircle(scheme.primary.copy(alpha = 0.5f * (1f - wave.value)), ring * (1f + 0.42f * wave.value), middle, style = Stroke(2.dp.toPx()))
        }
        phone(middle, radius, scheme.onSurfaceVariant, ground)
        val turned = Math.toRadians(angle.value.toDouble())
        val at = middle + Offset(cos(turned).toFloat(), sin(turned).toFloat()) * (ring * distance.value)
        val dot = radius * (0.2f + 0.04f * filled.value)
        // The ring stops short of the computer, as in the mark.
        drawCircle(ground, dot + 3.dp.toPx(), at)
        drawCircle(lerp(ground, scheme.primary, filled.value), dot, at)
        drawCircle(scheme.primary, dot, at, style = Stroke(2.dp.toPx()))
        val icon = Size(dot * 1.1f, dot * 1.1f)
        translate(at.x - icon.width / 2, at.y - icon.height / 2) {
            with(laptop) { draw(icon, colorFilter = ColorFilter.tint(lerp(scheme.primary, scheme.onPrimary, filled.value))) }
        }
    }
}

/** This phone, upright at the centre. */
private fun DrawScope.phone(middle: Offset, radius: Float, color: Color, screen: Color) {
    val body = Size(radius * 0.3f, radius * 0.52f)
    val corner = CornerRadius(radius * 0.075f)
    val topLeft = Offset(middle.x - body.width / 2, middle.y - body.height / 2)
    drawRoundRect(color, topLeft, body, corner)
    val edge = radius * 0.03f
    drawRoundRect(screen, topLeft + Offset(edge, edge), Size(body.width - 2 * edge, body.height - 2 * edge), CornerRadius(corner.x - edge))
    val bar = Size(body.width * 0.3f, radius * 0.018f)
    drawRoundRect(color, Offset(middle.x - bar.width / 2, topLeft.y + body.height - edge * 2.6f), bar, CornerRadius(bar.height))
}
