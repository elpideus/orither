package dev.orither.ui

import android.animation.ValueAnimator
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/*
 * How things move in the app, in one place: only to show where something came from or went, or that a
 * finger was felt. Only their place, size and opacity change, never the layout, so nothing holds up a tap.
 * With Android's animations off, everything is where it belongs at once.
 */

/** Quick at first and then gently into its place, for what comes or answers a finger. Any steeper, and the way there is over before an eye catches it. */
internal val Out = CubicBezierEasing(0.2f, 0.7f, 0.3f, 1f)

/** What goes is gone before what comes can be read, so that two texts never show through each other. */
internal val Going = fadeOut(tween(90, easing = LinearEasing))
internal val Coming = fadeIn(tween(180, 70, Out))

/** One page, or one state of a page, in place of another. */
internal fun swap() = Coming togetherWith Going

/** How far a page comes from the side. */
internal val DEEPER = 32.dp

/** Into a page: it comes [from] the side that leads on, so many pixels to the right or, below zero, to the left. */
internal fun deeper(from: Int): ContentTransform = Coming + slideInHorizontally(tween(220, 70, Out)) { from } togetherWith Going

/** Out of a page again: the one before comes from the other side. */
internal fun back(from: Int): ContentTransform = Coming + slideInHorizontally(tween(220, 70, Out)) { -from } togetherWith Going

/** While a finger pulls a page away: the one before lies under it, and shows through it only at the very end. */
internal fun pulled(from: Int): ContentTransform =
    EnterTransition.None togetherWith slideOutHorizontally(tween(220, easing = LinearEasing)) { from } + scaleOut(tween(220, easing = LinearEasing), 0.92f) + fadeOut(tween(40, 180, LinearEasing))

/** How long each part of a page takes into its place as the page opens, and how much later than the one before it. */
private const val ENTERS_MS = 300
private const val AFTER_EACH_OTHER_MS = 45

/** What a finger holds down gives way a little. [held] says when. */
@Composable
internal fun Modifier.givesWay(held: InteractionSource): Modifier {
    val pressed by held.collectIsPressedAsState()
    val size = animateFloatAsState(if (pressed) 0.96f else 1f, tween(if (pressed) 120 else 180, easing = Out), label = "held")
    return graphicsLayer {
        scaleX = size.value
        scaleY = size.value
    }
}

/**
 * The places of things that stand under each other. When one comes or goes, those below glide to where they
 * belong now, and a new one fades in there.
 */
internal class Glides(private val scope: CoroutineScope, private val on: () -> Boolean = ValueAnimator::areAnimatorsEnabled) {
    /** One of them: how far it still is from its place, and how much of it shows. */
    internal class Glide {
        var place: Int? = null
        var speed = 0f
        var gliding: Job? = null
        var late by mutableFloatStateOf(0f)
        var aside by mutableFloatStateOf(0f)
        var shows by mutableFloatStateOf(1f)
    }

    private val all = HashMap<Any, Glide>()
    private var width: Int? = null
    private var moves = false
    private var grown = false
    private var enter: IntOffset? = null

    /**
     * Before [place], for the things of one layout. At first, and after a turn, when it has another [width],
     * everything stands where it belongs, unless they [enter] now: then they come one after the other, each from
     * so far away. Something new in place of another is no news, and only shows.
     */
    fun begin(width: Int, keys: List<Any>, enter: IntOffset? = null) {
        val animated = on()
        this.enter = enter.takeIf { this.width == null && animated }
        moves = width == this.width && animated
        grown = keys.size > all.size
        this.width = width
        all.keys.retainAll(keys.toSet())
    }

    /** [key] belongs at [place]. */
    fun place(key: Any, place: Int): Glide {
        val glide = all.getOrPut(key, ::Glide)
        val before = glide.place
        glide.place = place
        val enter = enter
        when {
            enter != null -> glide.enter(enter, all.size - 1)
            !moves -> glide.rest()
            before == null -> if (grown) glide.appear()
            before != place -> glide.goFrom(glide.late + before - place)
        }
        return glide
    }

    private fun Glide.appear() {
        shows = 0f
        scope.launch { animate(0f, 1f, animationSpec = tween(180, 60, Out)) { value, _ -> shows = value } }
    }

    /** As the [nth]: only the first few wait for each other, or the last would keep a person waiting. */
    private fun Glide.enter(from: IntOffset, nth: Int) {
        val wait = AFTER_EACH_OTHER_MS * minOf(nth, 4)
        shows = 0f
        aside = from.x.toFloat()
        late = from.y.toFloat()
        scope.launch { animate(0f, 1f, animationSpec = tween(160, wait, Out)) { value, _ -> shows = value } }
        if (from.x != 0) scope.launch { animate(aside, 0f, animationSpec = tween(ENTERS_MS, wait, Out)) { value, _ -> aside = value } }
        if (from.y != 0) gliding = scope.launch { animate(late, 0f, animationSpec = tween(ENTERS_MS, wait, Out)) { value, _ -> late = value } }
    }

    private fun Glide.rest() {
        gliding?.cancel()
        late = 0f
        speed = 0f
    }

    private fun Glide.goFrom(far: Float) {
        gliding?.cancel()
        late = far
        gliding = scope.launch {
            animate(far, 0f, speed, spring(dampingRatio = 1f, stiffness = 700f)) { value, velocity ->
                late = value
                speed = velocity
            }
        }
    }
}

/** Has it where [glide] says it is by now. */
internal fun GraphicsLayerScope.at(glide: Glides.Glide) {
    translationX = glide.aside
    translationY = glide.late
    alpha = glide.shows
}

@Composable
internal fun rememberGlides(): Glides {
    val scope = rememberCoroutineScope()
    return remember { Glides(scope) }
}

/** A ring that goes out from [content] once [on], and [content] itself comes forward. Off, it steps back at once. */
@Composable
internal fun Greets(on: Boolean, colour: Color, content: @Composable () -> Unit) {
    val wave = remember { Animatable(1f) }
    val near = animateFloatAsState(if (on) 1f else 0.92f, if (on) spring(dampingRatio = 0.55f, stiffness = 400f) else tween(180, easing = Out), label = "near")
    var was by remember { mutableStateOf(on) }
    LaunchedEffect(on) {
        val came = on && !was
        was = on
        if (came) {
            wave.snapTo(0f)
            wave.animateTo(1f, tween(600, easing = Out))
        }
    }
    Box(
        Modifier.drawBehind {
            if (wave.value < 1f) drawCircle(colour.copy(alpha = 0.7f * (1 - wave.value)), size.minDimension * (0.4f + 0.32f * wave.value), style = Stroke(4.dp.toPx() * (1 - wave.value / 2)))
        }.graphicsLayer {
            scaleX = near.value
            scaleY = near.value
        },
    ) { content() }
}
