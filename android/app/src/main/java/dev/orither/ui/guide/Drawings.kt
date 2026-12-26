package dev.orither.ui.guide

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseInOutCubic
import androidx.compose.animation.core.EaseOutCubic
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.orither.R
import dev.orither.ui.Glyph
import dev.orither.ui.Number
import dev.orither.ui.control

/** How one maker draws its settings. Everything a drawing needs, so that each step is drawn once for all. */
private class Look(
    val page: Color,
    val row: Color,
    val ink: Color,
    val faint: Color,
    val accent: Color,
    val corner: Dp,
    /** One card for a group of rows, or a gap between its rows as on Google's newest. */
    val gap: Dp,
    val titleSize: Int,
    val switch: Pair<Dp, Dp>,
)

private val LocalLook = staticCompositionLocalOf<Look> { error("no look") }

@Composable
private fun lookOf(brand: Brand): Look {
    val scheme = MaterialTheme.colorScheme
    val samsung = brand == Brand.SAMSUNG
    return Look(
        // Orither's own greys: a phone's darker page would be a hole in this one.
        page = scheme.surfaceContainerLow,
        row = scheme.control,
        ink = scheme.onSurface,
        faint = scheme.onSurface.copy(alpha = 0.16f),
        accent = brand.accent ?: scheme.primary,
        corner = if (samsung) 22.dp else if (brand == Brand.STOCK) 18.dp else 16.dp,
        gap = if (brand == Brand.STOCK) 2.dp else 0.dp,
        titleSize = if (samsung) 24 else 21,
        switch = if (samsung) 38.dp to 21.dp else if (brand == Brand.STOCK) 44.dp to 26.dp else 42.dp to 24.dp,
    )
}

/**
 * The exact switch on this maker's page, being turned on once: what to look for, before the person
 * meets the real page. The words beside it say the same, so a screen reader passes it by.
 */
@Composable
internal fun Drawing(step: Step, modifier: Modifier = Modifier) {
    val brand = LocalBrand.current
    val words = LocalPhoneWords.current
    val app = stringResource(R.string.app_name)
    PhoneFrame(brand, modifier, if (step == Step.CONTROL) 244.dp else 212.dp) {
        when (step) {
            Step.CONTROL -> {
                // Two pages in one: the row in the list, and the switch behind it.
                Label(words.downloadedApps)
                Rows { Target(1) { Icon(); Line(app, Modifier.weight(1f)); Chevron() } }
                Spacer(Modifier.height(2.dp))
                Rows { Target(2) { Line(words.useOrither, Modifier.weight(1f)); DrawnSwitch() } }
            }
            Step.AUTOSTART -> {
                Title(words.autostart)
                Rows {
                    Blank()
                    Target { Icon(); Line(app, Modifier.weight(1f)); DrawnSwitch(turnsOn = !brand.managesApps) }
                    Blank()
                }
            }
            Step.NOTIFICATIONS -> {
                Title(app, icon = true)
                Rows { Target { Line(words.notificationAccess, Modifier.weight(1f)); DrawnSwitch() } }
                Blanks(1)
            }
            Step.FILES -> {
                Title(app, icon = true)
                Rows { Target { Line(words.allFiles, Modifier.weight(1f)); DrawnSwitch() } }
                Blanks(1)
            }
            Step.POPUPS -> {
                Title(stringResource(R.string.word_other_permissions))
                Rows {
                    Blank()
                    Target { Line(stringResource(R.string.word_popups), Modifier.weight(1f)); DrawnSwitch() }
                }
            }
            Step.DEVELOPER -> {
                val rows = buildNumberRows(brand)
                Title(rows.about)
                Rows {
                    Blank()
                    Target { Line(rows.build, Modifier.weight(1f)) }
                }
            }
            Step.NETWORK -> Question(words.allow, tick = stringResource(R.string.word_always_here))
            Step.AWAKE, Step.PERMISSIONS, Step.FULL_APP -> Question(words.allow)
        }
    }
}

/** Orither's page in the list of apps, with the entry that lifts the restriction. */
@Composable
internal fun RestrictedDrawing(modifier: Modifier = Modifier) {
    val brand = LocalBrand.current
    val words = LocalPhoneWords.current
    val look = lookOf(brand)
    PhoneFrame(brand, modifier) {
        if (brand == Brand.SAMSUNG) {
            Title(stringResource(R.string.app_name), icon = true)
            Blanks(1)
            Rows { Target { Line(words.restricted, Modifier.weight(1f)) } }
        } else {
            Box(Modifier.fillMaxWidth()) {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Title(stringResource(R.string.app_name), icon = true)
                    Blanks(2)
                }
                Box(
                    Modifier.align(Alignment.TopEnd).padding(top = 4.dp).shadow(6.dp, RoundedCornerShape(10.dp)).background(look.row)
                        .padding(vertical = 4.dp),
                ) { Row(Modifier.padding(horizontal = 14.dp, vertical = 10.dp).ring()) { Line(words.restricted) } }
            }
        }
    }
}

/** The top of a phone with a page of its settings, fading out below. */
@Composable
private fun PhoneFrame(brand: Brand, modifier: Modifier, height: Dp = 212.dp, page: @Composable ColumnScope.() -> Unit) {
    val look = lookOf(brand)
    val density = LocalDensity.current
    val shape = RoundedCornerShape(topStart = 30.dp, topEnd = 30.dp)
    // Drawn, not read: it keeps its size when the phone's text is larger, and the words beside it grow.
    CompositionLocalProvider(LocalDensity provides Density(density.density, 1f), LocalLook provides look) {
        Column(
            modifier
                .clearAndSetSemantics {}
                .widthIn(max = 300.dp)
                .fillMaxWidth()
                .height(height)
                .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent {
                    drawContent()
                    drawRect(Brush.verticalGradient(1f - 48.dp / height to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
                }
                .background(look.page, shape)
                .border(2.dp, MaterialTheme.colorScheme.outlineVariant, shape)
                .padding(horizontal = 14.dp),
        ) {
            Box(Modifier.fillMaxWidth().padding(top = 9.dp, bottom = 6.dp), Alignment.Center) {
                Box(Modifier.size(7.dp).background(look.faint, CircleShape))
            }
            Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), content = page)
        }
    }
}

@Composable
private fun Title(text: String, icon: Boolean = false) {
    val look = LocalLook.current
    Row(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        if (icon) Icon()
        Text(text, color = look.ink, fontSize = look.titleSize.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Orither's icon, as the phone's own lists show it. */
@Composable
private fun Icon(size: Dp = 26.dp) {
    Box(Modifier.size(size).background(colorResource(R.color.launcher_background), CircleShape), Alignment.Center) {
        Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.size(size * 1.5f))
    }
}

@Composable
private fun Rows(rows: @Composable ColumnScope.() -> Unit) {
    val look = LocalLook.current
    Column(Modifier.clip(RoundedCornerShape(look.corner)).background(if (look.gap > 0.dp) look.page else look.row), Arrangement.spacedBy(look.gap), content = rows)
}

/** Rows about other things, only hinted at. */
@Composable
private fun Blanks(count: Int) = Rows { repeat(count) { Blank(it) } }

@Composable
private fun Blank(index: Int = 0) {
    val look = LocalLook.current
    Row(Modifier.fillMaxWidth().background(look.row).padding(horizontal = 14.dp, vertical = 13.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Box(Modifier.size(20.dp).background(look.faint, CircleShape))
        Box(Modifier.width(if (index % 2 == 0) 104.dp else 76.dp).height(8.dp).background(look.faint, CircleShape))
    }
}

@Composable
private fun Label(text: String) {
    Text(text, Modifier.padding(start = 8.dp, top = 6.dp), LocalLook.current.ink.copy(alpha = 0.7f), fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun Chevron() = Glyph(R.drawable.ic_next, tint = LocalLook.current.ink.copy(alpha = 0.5f), size = 18.dp)

/** The row the person is looking for: [move] is its place among the moves, where there are several. */
@Composable
private fun Target(move: Int? = null, content: @Composable RowScope.() -> Unit) {
    val look = LocalLook.current
    Row(
        Modifier.fillMaxWidth().background(look.row).padding(6.dp).ring().padding(horizontal = 8.dp, vertical = 8.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        move?.let { Number(it, color = MaterialTheme.colorScheme.primary) }
        content()
    }
}

@Composable
private fun Line(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier, LocalLook.current.ink, fontSize = 14.sp, fontWeight = FontWeight.Medium, lineHeight = 17.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun Modifier.ring(): Modifier {
    val color = MaterialTheme.colorScheme.primary
    return drawBehind {
        val out = 5.dp.toPx()
        drawRoundRect(
            color,
            Offset(-out + 3.dp.toPx(), -out + 3.dp.toPx()),
            Size(size.width + 2 * out - 6.dp.toPx(), size.height + 2 * out - 6.dp.toPx()),
            CornerRadius(12.dp.toPx()),
            style = Stroke(2.dp.toPx()),
        )
    }
}

/** The switch, touched once a moment after it shows. Previews and still pictures have it done. */
@Composable
private fun DrawnSwitch(turnsOn: Boolean = true) {
    val look = LocalLook.current
    val still = LocalInspectionMode.current
    val on = remember { Animatable(if (still == turnsOn) 1f else 0f) }
    val finger = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        if (still) return@LaunchedEffect
        finger.animateTo(1f, tween(260, 700, EaseOutCubic))
        on.animateTo(if (turnsOn) 1f else 0f, tween(200, easing = EaseInOutCubic))
        finger.animateTo(0f, tween(300, 120, EaseOutCubic))
    }
    val (width, height) = look.switch
    val touch = MaterialTheme.colorScheme.onSurface
    Box(
        Modifier.size(width, height).drawBehind {
            val radius = size.height / 2
            drawRoundRect(lerp(look.faint, look.accent, on.value), cornerRadius = CornerRadius(radius))
            val knob = radius - 3.dp.toPx()
            val x = radius + (size.width - 2 * radius) * on.value
            drawCircle(Color.White, knob, Offset(x, radius))
            if (finger.value > 0f) drawCircle(touch.copy(alpha = 0.22f * finger.value), radius * (1.9f - 0.5f * finger.value), Offset(x, radius))
        },
    )
}

/** Android's own question, as it is on every phone, with the answer to give. */
@Composable
private fun ColumnScope.Question(allow: String, tick: String? = null) {
    val look = LocalLook.current
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier.align(Alignment.CenterHorizontally).padding(top = 8.dp).widthIn(max = 236.dp).fillMaxWidth()
            .shadow(6.dp, RoundedCornerShape(24.dp)).background(look.row).padding(14.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterHorizontally,
    ) {
        Icon(22.dp)
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Box(Modifier.width(150.dp).height(8.dp).background(look.faint, CircleShape))
            Box(Modifier.width(96.dp).height(8.dp).background(look.faint, CircleShape))
        }
        tick?.let {
            Row(Modifier.padding(bottom = 6.dp).fillMaxWidth().ring().padding(horizontal = 6.dp, vertical = 2.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Box(Modifier.size(18.dp).background(scheme.primary, RoundedCornerShape(4.dp)), Alignment.Center) {
                    Glyph(R.drawable.ic_check, tint = scheme.onPrimary, size = 14.dp)
                }
                Text(it, color = look.ink, fontSize = 13.sp, lineHeight = 16.sp)
            }
        }
        Box(Modifier.fillMaxWidth().ring()) {
            Box(Modifier.fillMaxWidth().background(scheme.primaryContainer, RoundedCornerShape(10.dp)).padding(vertical = 8.dp), Alignment.Center) {
                Text(allow, color = scheme.onPrimaryContainer, fontSize = 14.sp, fontWeight = FontWeight.Medium)
            }
        }
        Box(Modifier.fillMaxWidth().background(look.faint, RoundedCornerShape(10.dp)).height(26.dp))
    }
}
