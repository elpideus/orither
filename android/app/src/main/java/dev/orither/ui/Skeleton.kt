package dev.orither.ui

import android.animation.ValueAnimator
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.unit.LayoutDirection
import kotlinx.coroutines.delay

/** What takes no longer than this never shows that it was waited for, which would only flash. */
private const val AFTER_MS = 300L

/** The sheen crosses, and then there is a rest. */
private const val CROSSES_MS = 1_100
private const val ROUND_MS = 1_800

/** How wide the sheen is, in parts of what it crosses, and how much lighter it makes that, or darker in a light theme. */
private const val BAND = 0.6f
private const val SHEEN = 0.05f

/**
 * The place of something that is still on its way, in the shape it will have. It is as large as that from the
 * first moment on, so that nothing moves as it comes. One sheen goes over all of it, in the direction one reads,
 * and none where animations are off. [words] say to a screen reader what is waited for.
 */
@Composable
internal fun Skeleton(words: String, modifier: Modifier = Modifier, shape: @Composable () -> Unit) {
    // A preview is one moment, and that is to be a later one.
    val still = LocalInspectionMode.current
    var late by remember { mutableStateOf(still) }
    LaunchedEffect(Unit) {
        delay(AFTER_MS)
        late = true
    }
    val shows = animateFloatAsState(if (late) 1f else 0f, tween(180, easing = Out), label = "skeleton")
    val sheen = if (late && ValueAnimator.areAnimatorsEnabled()) sheen() else null
    val light = MaterialTheme.colorScheme.onSurface.copy(alpha = SHEEN)
    Box(
        modifier
            .clearAndSetSemantics {
                if (!late) return@clearAndSetSemantics
                contentDescription = words
                progressBarRangeInfo = ProgressBarRangeInfo.Indeterminate
                liveRegion = LiveRegionMode.Polite
            }
            .graphicsLayer {
                alpha = shows.value
                // The sheen only goes where something is drawn.
                compositingStrategy = CompositingStrategy.Offscreen
            }
            .drawWithCache {
                val band = size.width * BAND
                val brush = Brush.horizontalGradient(listOf(light.copy(alpha = 0f), light, light.copy(alpha = 0f)), 0f, band)
                onDrawWithContent {
                    drawContent()
                    val gone = sheen?.value ?: return@onDrawWithContent
                    val along = if (layoutDirection == LayoutDirection.Rtl) 1 - gone else gone
                    translate(along * (size.width + band) - band) { drawRect(brush, size = Size(band, size.height), blendMode = BlendMode.SrcAtop) }
                }
            },
    ) { shape() }
}

@Composable
private fun sheen(): State<Float> = rememberInfiniteTransition("sheen").animateFloat(
    0f,
    1f,
    infiniteRepeatable(
        keyframes {
            durationMillis = ROUND_MS
            0f at 0 using LinearEasing
            1f at CROSSES_MS
        },
    ),
    label = "sheen",
)

/** Where a picture or a button will be. */
@Composable
internal fun Bone(modifier: Modifier = Modifier, shape: Shape = MaterialTheme.shapes.small) = Box(modifier.background(MaterialTheme.colorScheme.edge, shape))

/** Where a line of text will be, as high as a line in this place is, and [part] of its width long. */
@Composable
internal fun BoneLine(part: Float) {
    val colour = MaterialTheme.colorScheme.edge
    Text(
        "",
        Modifier.fillMaxWidth(part).drawBehind {
            val thick = size.height / 2
            drawRoundRect(colour, Offset(0f, (size.height - thick) / 2), Size(size.width, thick), CornerRadius(thick / 2))
        },
    )
}
