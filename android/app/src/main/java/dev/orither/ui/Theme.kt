package dev.orither.ui

import android.app.UiModeManager
import android.os.Build
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Orither's own greys, the same as on the computer (DESIGN.md): the page is the darkest, each layer on it
 * is a small step lighter, and an [edge] tells them apart rather than the fill. No cast of colour in any.
 */
private class Greys(
    val page: Color,
    val sheet: Color,
    val card: Color,
    val control: Color,
    val touched: Color,
    val edge: Color,
    /** Round what can be touched and has no words of its own, 3:1 on every layer. */
    val outline: Color,
    val text: Color,
    val dim: Color,
) {
    /** The same for somebody who asked Android for more contrast, from 0 to 1. */
    fun stronger(by: Float) = Greys(
        page, sheet, card, control, touched,
        edge = lerp(edge, outline, by),
        outline = lerp(outline, text, by),
        text = text,
        dim = lerp(dim, text, by),
    )
}

private val DarkGreys = Greys(
    page = Color(0xFF171717),
    sheet = Color(0xFF1C1C1C),
    card = Color(0xFF202020),
    control = Color(0xFF252525),
    touched = Color(0xFF2C2C2C),
    edge = Color(0xFF2E2E2E),
    outline = Color(0xFF767676),
    text = Color(0xFFEBEBEB),
    dim = Color(0xFFA0A0A0),
)

private val LightGreys = Greys(
    page = Color(0xFFF3F3F3),
    sheet = Color(0xFFF9F9F9),
    card = Color(0xFFFDFDFD),
    control = Color(0xFFFFFFFF),
    touched = Color(0xFFEDEDED),
    edge = Color(0xFFDCDCDC),
    outline = Color(0xFF808080),
    text = Color(0xFF1B1B1B),
    dim = Color(0xFF5C5C5C),
)

/** The icon's green, for phones before Android 12, which have no accent of their own. */
private val GreenDark = darkColorScheme(
    primary = Color(0xFF3DDC84),
    onPrimary = Color(0xFF0B2616),
    primaryContainer = Color(0xFF1F4A32),
    onPrimaryContainer = Color(0xFFB9F5D0),
    inversePrimary = Color(0xFF11743D),
)

private val GreenLight = lightColorScheme(
    primary = Color(0xFF11743D),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFCDEFDB),
    onPrimaryContainer = Color(0xFF0B4A27),
    inversePrimary = Color(0xFF3DDC84),
)

/** Material's roles in these greys. Only the accent and the red stay the scheme's own. */
private fun ColorScheme.on(greys: Greys, inverse: Greys) = copy(
    secondary = greys.dim,
    onSecondary = greys.page,
    secondaryContainer = greys.control,
    onSecondaryContainer = greys.text,
    tertiary = primary,
    onTertiary = onPrimary,
    tertiaryContainer = primaryContainer,
    onTertiaryContainer = onPrimaryContainer,
    background = greys.page,
    onBackground = greys.text,
    surface = greys.page,
    onSurface = greys.text,
    surfaceVariant = greys.control,
    onSurfaceVariant = greys.dim,
    surfaceTint = greys.text,
    inverseSurface = inverse.control,
    inverseOnSurface = inverse.text,
    outline = greys.outline,
    outlineVariant = greys.edge,
    surfaceDim = greys.page,
    surfaceBright = greys.touched,
    surfaceContainerLowest = greys.page,
    surfaceContainerLow = greys.sheet,
    surfaceContainer = greys.card,
    surfaceContainerHigh = greys.control,
    surfaceContainerHighest = greys.control,
)

/** Orither's greys with the phone's own accent from Android 12 on, else the icon's green. */
@Composable
private fun colors(dark: Boolean, dynamic: Boolean): ColorScheme {
    val context = LocalContext.current
    val accent = when {
        !dynamic || Build.VERSION.SDK_INT < Build.VERSION_CODES.S -> if (dark) GreenDark else GreenLight
        dark -> dynamicDarkColorScheme(context)
        else -> dynamicLightColorScheme(context)
    }
    val contrast = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) 0f else {
        context.getSystemService(UiModeManager::class.java).contrast.coerceIn(0f, 1f)
    }
    val greys = (if (dark) DarkGreys else LightGreys).stronger(contrast)
    return accent.on(greys, inverse = if (dark) LightGreys else DarkGreys)
}

/** Material's type with titles that stand out by weight as well as size and break into even lines, and text set a little closer. */
private val Type = Typography().run {
    copy(
        headlineLargeEmphasized = headlineLargeEmphasized.copy(fontWeight = FontWeight.SemiBold, lineBreak = LineBreak.Heading),
        headlineMediumEmphasized = headlineMediumEmphasized.copy(fontWeight = FontWeight.SemiBold, lineBreak = LineBreak.Heading),
        headlineSmallEmphasized = headlineSmallEmphasized.copy(fontWeight = FontWeight.SemiBold, lineBreak = LineBreak.Heading),
        titleLargeEmphasized = titleLargeEmphasized.copy(fontWeight = FontWeight.SemiBold),
        titleMedium = titleMedium.copy(letterSpacing = 0.sp),
        bodyLarge = bodyLarge.copy(letterSpacing = 0.1.sp),
        bodyMedium = bodyMedium.copy(letterSpacing = 0.1.sp),
    )
}

/**
 * On a phone in Arabic or Hebrew the pages are the other way round while their words are English still:
 * each text then runs in its own direction, and lines up with the page.
 */
private val TypeTurned = Type.run {
    fun turned(style: TextStyle) = style.copy(textDirection = TextDirection.Content, textAlign = TextAlign.Right)
    copy(
        bodyLarge = turned(bodyLarge),
        bodyMedium = turned(bodyMedium),
        bodySmall = turned(bodySmall),
        headlineLargeEmphasized = turned(headlineLargeEmphasized),
        headlineMediumEmphasized = turned(headlineMediumEmphasized),
        headlineSmallEmphasized = turned(headlineSmallEmphasized),
        labelLarge = turned(labelLarge),
        labelMedium = turned(labelMedium),
        titleLarge = turned(titleLarge),
        titleLargeEmphasized = turned(titleLargeEmphasized),
        titleMedium = turned(titleMedium),
        titleSmall = turned(titleSmall),
    )
}

/** Has the pages reach under the system's bars, and Android put no tint of its own behind its three buttons. */
internal fun ComponentActivity.edgeToEdge() {
    enableEdgeToEdge()
    window.isNavigationBarContrastEnforced = false
}

/** What every page lies on, up to under the bars of the system. */
internal val ColorScheme.page: Color get() = surface

/** A group of rows or a tile on the [page] or in a sheet, with an [edge] round it. */
internal val ColorScheme.card: Color get() = surfaceContainer

/** A button, a key or a field, on any layer. */
internal val ColorScheme.control: Color get() = surfaceContainerHighest

/** The hairline round a card or a control, and between rows. */
internal val ColorScheme.edge: Color get() = outlineVariant

/** The line along the bar's edge, which has to show the shape of its bump: clearer than an [edge] where that is faint. */
internal val ColorScheme.rim: Color get() = if (page.luminance() < 0.5f) lerp(edge, outline, 1 / 6f) else edge

/** Nothing round what [lit] fills with the accent, which stands out by itself. */
@Composable
internal fun hairline(lit: Boolean = false) = BorderStroke(1.dp, if (lit) Color.Transparent else MaterialTheme.colorScheme.edge)

@Composable
internal fun OritherTheme(dark: Boolean = isSystemInDarkTheme(), dynamic: Boolean = true, content: @Composable () -> Unit) {
    // The quiet scheme: nothing here bounces but a computer arriving (Orbit.kt).
    MaterialTheme(colors(dark, dynamic), MotionScheme.standard(), typography = if (LocalLayoutDirection.current == LayoutDirection.Rtl) TypeTurned else Type) {
        // Material's own is black in any theme until a surface sets it, and not every page lies on one.
        CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface, content)
    }
}
