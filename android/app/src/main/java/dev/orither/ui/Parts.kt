package dev.orither.ui

import androidx.annotation.DrawableRes
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.runtime.key
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.contentColorFor
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogWindowProvider
import dev.orither.R

/** Space at the sides of a page. */
internal val PageSide = 16.dp

/** From this font scale on, things that stood side by side stand under each other. */
internal const val LARGE_TEXT = 1.5f

@Composable
internal fun largeText(): Boolean = LocalDensity.current.fontScale >= LARGE_TEXT

/** A page too low for its extras: a small phone on its side, or half a screen. */
@Composable
internal fun lowScreen(): Boolean = LocalConfiguration.current.screenHeightDp < ROOM

/** A page whose words fill it, for its height or for the size of its text: pictures come after them, or not at all. */
@Composable
internal fun crowded(): Boolean = LocalConfiguration.current.screenHeightDp / LocalDensity.current.fontScale < ROOM

/** The height, in dp, that a page with a picture, a few words and its buttons needs. */
private const val ROOM = 480

@Composable
internal fun Glyph(@DrawableRes icon: Int, modifier: Modifier = Modifier, tint: Color = LocalContentColor.current, size: Dp = 24.dp, label: String? = null) {
    Icon(painterResource(icon), label, modifier.size(size), tint)
}

/**
 * A page: its title is the first thing in what scrolls, so that it wraps at any text size, and
 * shows small in the bar once it has scrolled away.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Page(
    title: String?,
    modifier: Modifier = Modifier,
    /** What stands in the bar from the start, on a page that has no title of its own. */
    name: String? = null,
    onBack: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    sections: Sections.() -> Unit,
) {
    val scroll = rememberScrollState()
    // With little height the title is in the bar from the start, and the page begins under it.
    val low = lowScreen()
    var titleHeight by remember { mutableIntStateOf(Int.MAX_VALUE) }
    val titleGone by remember { derivedStateOf { scroll.value > titleHeight } }
    Scaffold(
        modifier,
        containerColor = MaterialTheme.colorScheme.page,
        contentWindowInsets = WindowInsets.safeDrawing,
        topBar = {
            TopAppBar(
                title = {
                    AnimatedVisibility((titleGone || low) && title != null || name != null, enter = Coming, exit = Going) {
                        // Large text makes a title too wide for the bar, which has room for one line.
                        val (small, normal) = MaterialTheme.typography.run { bodyMedium.fontSize to titleLarge.fontSize }
                        Text(
                            (name ?: title).orEmpty(),
                            if (low) Modifier.semantics { heading() } else Modifier,
                            autoSize = TextAutoSize.StepBased(minFontSize = small, maxFontSize = normal),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                },
                navigationIcon = { onBack?.let { BackButton(it) } },
                actions = actions,
                expandedHeight = if (low) LOW_BAR else TopAppBarDefaults.TopAppBarExpandedHeight,
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.page,
                    scrolledContainerColor = MaterialTheme.colorScheme.page,
                ),
            )
        },
    ) { inner ->
        val heading: @Composable () -> Unit = {
            Text(
                title.orEmpty(),
                Modifier
                    .padding(start = 8.dp, end = 8.dp, top = 8.dp, bottom = 24.dp)
                    .onSizeChanged { size -> titleHeight = size.height }
                    .semantics { heading() },
                style = MaterialTheme.typography.headlineLargeEmphasized,
            )
        }
        Columns(
            scroll,
            Modifier.fillMaxSize().clearOfButtons().verticalScroll(scroll).padding(inner).padding(start = maxOf(PageSide, LocalBarRoom.current.side), end = PageSide, bottom = 24.dp),
            apart = 16.dp,
            title = heading.takeIf { title != null && !low },
            enter = FOLLOWS,
            sections = sections,
        )
    }
}

/** The bar over a page with little height. */
private val LOW_BAR = 48.dp

/** One of the bar's own pages: its title scrolls with its [sections]. */
@Composable
internal fun TabPage(title: String, sections: Sections.() -> Unit) {
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    val direction = LocalLayoutDirection.current
    val scheme = MaterialTheme.colorScheme
    val bar = LocalBarRoom.current
    val low = lowScreen()
    val scroll = rememberScrollState()
    val room = PaddingValues(
        // The rail stands clear of a camera itself, and the page beside it.
        start = (if (bar.rail > 0.dp) 0.dp else insets.calculateStartPadding(direction)) + maxOf(PageSide, bar.side),
        top = insets.calculateTopPadding(),
        end = insets.calculateEndPadding(direction) + PageSide,
        bottom = insets.calculateBottomPadding() + maxOf(PageSide, bar.bottom),
    )
    BoxWithConstraints(
        Modifier.fillMaxSize().drawWithContent {
            drawContent()
            // Nothing scrolls behind the clock.
            drawRect(scheme.page, size = Size(size.width, insets.calculateTopPadding().toPx()))
        },
    ) {
        Columns(
            scroll,
            Modifier.fillMaxSize().verticalScroll(scroll).padding(room),
            height = maxHeight - room.calculateTopPadding() - room.calculateBottomPadding(),
            title = {
                Text(
                    title,
                    Modifier.padding(horizontal = 8.dp).padding(top = if (low) 8.dp else 20.dp, bottom = if (low) 8.dp else 16.dp).semantics { heading() },
                    color = scheme.onSurface,
                    style = if (low) MaterialTheme.typography.titleLargeEmphasized else MaterialTheme.typography.headlineMediumEmphasized,
                )
            },
            sections = sections,
        )
    }
}

/** Keeps what scrolls from showing behind the system's three buttons, where the phone has them. */
@Composable
internal fun Modifier.clearOfButtons(): Modifier {
    val buttons = WindowInsets.tappableElement
    val page = MaterialTheme.colorScheme.page
    return drawWithContent {
        drawContent()
        val height = buttons.getBottom(this).toFloat()
        drawRect(page, Offset(0f, size.height - height), Size(size.width, height))
    }
}

@Composable
internal fun BackButton(onClick: () -> Unit) {
    val label = stringResource(R.string.back)
    IconButton(onClick, Modifier.semantics { contentDescription = label }) { Glyph(R.drawable.ic_back) }
}

/** The screen's one main button. While it is [busy] it turns a small circle and takes no tap. */
@Composable
internal fun MainButton(text: String, modifier: Modifier = Modifier, @DrawableRes icon: Int? = null, enabled: Boolean = true, busy: Boolean = false, onClick: () -> Unit) {
    val height = ButtonDefaults.MediumContainerHeight
    Button(
        onClick,
        ButtonDefaults.shapesFor(height),
        modifier.heightIn(min = height),
        enabled = enabled && !busy,
        // Its words say what is going on, so they stay easy to read.
        colors = if (busy) ButtonDefaults.buttonColors(disabledContentColor = MaterialTheme.colorScheme.onSurfaceVariant) else ButtonDefaults.buttonColors(),
        contentPadding = PaddingValues(horizontal = 24.dp, vertical = 12.dp),
    ) {
        if (busy) {
            CircularProgressIndicator(Modifier.size(18.dp).clearAndSetSemantics {}, LocalContentColor.current, strokeWidth = 2.dp, trackColor = Color.Transparent)
            Spacer(Modifier.size(10.dp))
        }
        ButtonWords(text, icon.takeIf { !busy }, 20.dp)
    }
}

/** Every other button that stands on its own: tonal, so that it never competes with the main one. */
@Composable
internal fun QuietButton(text: String, modifier: Modifier = Modifier, @DrawableRes icon: Int? = null, enabled: Boolean = true, onClick: () -> Unit) {
    val height = 48.dp
    FilledTonalButton(
        onClick,
        ButtonDefaults.shapesFor(height),
        modifier.heightIn(min = height),
        enabled = enabled,
        border = hairline(),
        contentPadding = PaddingValues(horizontal = 20.dp, vertical = 10.dp),
    ) { ButtonWords(text, icon, 18.dp) }
}

/** The way out, or a small extra. */
@Composable
internal fun PlainButton(text: String, modifier: Modifier = Modifier, color: Color = MaterialTheme.colorScheme.primary, onClick: () -> Unit) {
    TextButton(
        onClick,
        ButtonDefaults.shapesFor(48.dp),
        modifier.heightIn(min = 48.dp),
        colors = ButtonDefaults.textButtonColors(contentColor = color),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
    ) { ButtonWords(text, null, 18.dp) }
}

@Composable
private fun RowScope.ButtonWords(text: String, @DrawableRes icon: Int?, size: Dp) {
    icon?.let {
        Glyph(it, size = size)
        Spacer(Modifier.size(8.dp))
    }
    Text(text, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
}

/** A small heading over a [Group]. */
@Composable
internal fun Heading(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier.endsHeading().padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.titleSmall,
    )
}

/** Collects the rows of a [Group]. */
internal class Rows {
    internal val all = mutableListOf<Pair<Any, @Composable () -> Unit>>()

    /** [key] tells it from the others where rows come and go. No two may have the same. */
    fun row(key: Any = all.size, row: @Composable () -> Unit) {
        all += key to row
    }
}

/** Rows about one topic on one card, with hairlines between them. */
@Composable
internal fun Group(heading: String? = null, modifier: Modifier = Modifier, rows: Rows.() -> Unit) {
    val all = Rows().apply(rows).all
    if (all.isEmpty()) return
    val glides = rememberGlides()
    val keys = all.map { it.first }
    Column(modifier.fillMaxWidth()) {
        heading?.let { Heading(it) }
        Surface(Modifier.fillMaxWidth(), MaterialTheme.shapes.large, MaterialTheme.colorScheme.card, border = hairline()) {
            Layout({
                all.forEachIndexed { index, (key, row) ->
                    key(key) {
                        Column {
                            if (index > 0) HorizontalDivider()
                            row()
                        }
                    }
                }
            }) { rows, constraints ->
                val made = rows.map { it.measure(constraints.copy(minHeight = 0)) }
                layout(constraints.maxWidth, made.sumOf { it.height }) {
                    glides.begin(constraints.maxWidth, keys)
                    var y = 0
                    made.forEachIndexed { index, it ->
                        val glide = glides.place(keys[index], y)
                        it.placeRelativeWithLayer(0, y) { at(glide) }
                        y += it.height
                    }
                }
            }
        }
    }
}

/** Rows keep the card's colour and corners, also while they are touched. */
@Composable
private fun rowColors() = Color.Transparent.let { ListItemDefaults.colors(containerColor = it, disabledContainerColor = it) }

@Composable
private fun rowShapes() = RectangleShape.let { ListItemDefaults.shapes(it, it, it, it, it, it) }

/** A row that opens something, or only says something when [onClick] is null. [number] is for steps, in an icon's place. */
@Composable
internal fun NavRow(
    title: String,
    modifier: Modifier = Modifier,
    about: String? = null,
    @DrawableRes icon: Int? = null,
    number: Int? = null,
    /** In an icon's place. */
    picture: @Composable (() -> Unit)? = null,
    enabled: Boolean = true,
    trailing: @Composable (() -> Unit)? = null,
    onClick: (() -> Unit)?,
) {
    val leading: @Composable (() -> Unit)? = picture ?: icon?.let { { Glyph(it) } } ?: number?.let { { Number(it) } }
    val supporting: @Composable (() -> Unit)? = about?.let { { Text(it) } }
    if (onClick == null) {
        ListItem(modifier, leadingContent = leading, trailingContent = trailing, supportingContent = supporting, shapes = rowShapes(), colors = rowColors()) { Text(title) }
    } else {
        ListItem(onClick, modifier, enabled, leadingContent = leading, trailingContent = trailing, supportingContent = supporting, shapes = rowShapes(), colors = rowColors()) { Text(title) }
    }
}

/** The place of a [NavRow] with a picture of [size], as high as that one is where each of its texts takes one line. */
@Composable
internal fun RowBones(size: Dp, title: Float, about: Float) =
    ListItem({}, enabled = false, leadingContent = { Bone(Modifier.size(size)) }, supportingContent = { BoneLine(about) }, shapes = rowShapes(), colors = rowColors()) { BoneLine(title) }

/** A row about something with a button of its own, which comes under the words when those are large or have little room. */
@Composable
internal fun ActionRow(title: String, about: String?, @DrawableRes icon: Int, action: String, modifier: Modifier = Modifier, main: Boolean = false, onAction: () -> Unit) {
    val button: @Composable () -> Unit = {
        val label = "$action, $title"
        val named = Modifier.semantics { contentDescription = label }
        if (main) SmallButton(action, named, MaterialTheme.colorScheme.primary, onAction) else SmallButton(action, named, MaterialTheme.colorScheme.control, onAction)
    }
    val large = largeText()
    BoxWithConstraints(modifier) {
        if (large || maxWidth < ACTION_BESIDE) {
            Column {
                NavRow(title, about = about, icon = icon, onClick = null)
                Box(Modifier.padding(start = 52.dp, bottom = 12.dp)) { button() }
            }
        } else {
            NavRow(title, about = about, icon = icon, trailing = button, onClick = null)
        }
    }
}

/** From this width on a row has room for its words and for a button beside them. */
private val ACTION_BESIDE = 280.dp

@Composable
private fun SmallButton(text: String, modifier: Modifier, color: Color, onClick: () -> Unit) {
    val lit = color == MaterialTheme.colorScheme.primary
    Surface(onClick, modifier.minimumInteractiveComponentSize(), shape = CircleShape, color = color, border = hairline(lit)) {
        Box(Modifier.heightIn(min = 36.dp).padding(horizontal = 16.dp, vertical = 8.dp), Alignment.Center) {
            Text(text, style = MaterialTheme.typography.labelLarge, maxLines = 1)
        }
    }
}

/** Something to tap that is a picture over a word or two. */
@Composable
internal fun Tile(text: String, @DrawableRes icon: Int, modifier: Modifier = Modifier, enabled: Boolean = true, tall: Boolean = false, small: Boolean = false, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val away = stringResource(R.string.route_away)
    val touches = remember { MutableInteractionSource() }
    val lit = animateFloatAsState(if (enabled) 1f else 0.5f, tween(180, easing = Out), label = "lit")
    Surface(
        onClick,
        modifier.givesWay(touches).semantics { if (!enabled) stateDescription = away },
        enabled,
        MaterialTheme.shapes.large,
        scheme.card,
        scheme.onSurface,
        border = hairline(),
        interactionSource = touches,
    ) {
        val style = if (small) MaterialTheme.typography.labelMedium else MaterialTheme.typography.labelLarge
        Layout(
            {
                Glyph(icon)
                Text(text, style = style.copy(letterSpacing = 0.sp), textAlign = TextAlign.Center)
            },
            Modifier.graphicsLayer { alpha = lit.value }.padding(horizontal = 4.dp, vertical = if (tall) 20.dp else 14.dp),
        ) { (picture, words), constraints ->
            // A tile as wide as a button is as low as one: its word stands beside the picture, where it fits.
            val room = constraints.maxWidth - 2 * 36.dp.roundToPx()
            val flat = constraints.hasBoundedWidth && constraints.maxWidth >= FLAT_TILE.roundToPx() && words.maxIntrinsicWidth(Constraints.Infinity) <= room
            val gap = (if (flat) 12.dp else 8.dp).roundToPx()
            val loose = constraints.copy(minWidth = 0, minHeight = 0)
            val placedPicture = 24.dp.roundToPx().let { picture.measure(Constraints.fixed(it, it)) }
            val placedWords = words.measure(if (flat) loose.copy(maxWidth = loose.maxWidth - 2 * (placedPicture.width + gap)) else loose)
            val across = if (flat) placedPicture.width + gap + placedWords.width else maxOf(placedPicture.width, placedWords.width)
            val down = if (flat) maxOf(placedPicture.height, placedWords.height) else placedPicture.height + gap + placedWords.height
            val width = maxOf(across, constraints.minWidth)
            val height = maxOf(down, constraints.minHeight)
            layout(width, height) {
                val x = (width - across) / 2
                val y = (height - down) / 2
                if (flat) {
                    placedPicture.placeRelative(x, (height - placedPicture.height) / 2)
                    placedWords.placeRelative(x + placedPicture.width + gap, (height - placedWords.height) / 2)
                } else {
                    placedPicture.placeRelative((width - placedPicture.width) / 2, y)
                    placedWords.placeRelative((width - placedWords.width) / 2, y + placedPicture.height + gap)
                }
            }
        }
    }
}

/** From this width on a [Tile] is flat. */
private val FLAT_TILE = 180.dp

/** Tiles next to each other, as many as have room for their longest word, and with no gap in the last row. */
@Composable
internal fun Tiles(count: Int, tile: @Composable (index: Int) -> Unit) {
    Layout({ repeat(count) { Box(propagateMinConstraints = true) { tile(it) } } }) { tiles, constraints ->
        val gap = 8.dp.roundToPx()
        fun wide(across: Int) = (constraints.maxWidth - gap * (across - 1)) / across
        val widest = tiles.maxOfOrNull { it.minIntrinsicWidth(Constraints.Infinity) } ?: 0
        val across = (count downTo 1).filter { count % it == 0 }.let { ways -> ways.firstOrNull { wide(it) >= widest } ?: 1 }
        val width = wide(across)
        val rows = tiles.chunked(across).map { row ->
            val height = row.maxOf { it.minIntrinsicHeight(width) }
            row.map { it.measure(Constraints.fixed(width, height)) }
        }
        layout(constraints.maxWidth, rows.sumOf { it.first().height } + gap * (rows.size - 1)) {
            var y = 0
            rows.forEach { row ->
                row.forEachIndexed { index, it -> it.placeRelative(index * (width + gap), y) }
                y += row.first().height + gap
            }
        }
    }
}

/** The number of a step, in a circle. */
@Composable
internal fun Number(number: Int, modifier: Modifier = Modifier, color: Color = MaterialTheme.colorScheme.control) {
    // As large as the text needs it, at any text size.
    val side = with(LocalDensity.current) { 28.sp.toDp() }
    Box(modifier.size(side).background(color, CircleShape).border(hairline(lit = color == MaterialTheme.colorScheme.primary), CircleShape), Alignment.Center) {
        Text("$number", color = contentColorFor(color), style = MaterialTheme.typography.labelLarge)
    }
}

/**
 * A row with two targets: the words open the thing's own page, the switch turns it on or off.
 * [state] is what it is, in a word or two, since a switch alone cannot say "asks each time".
 */
@Composable
internal fun SwitchRow(
    title: String,
    state: String,
    on: Boolean,
    @DrawableRes icon: Int,
    modifier: Modifier = Modifier,
    onOpen: () -> Unit,
    onSwitch: (Boolean) -> Unit,
) {
    ListItem(
        onOpen,
        modifier,
        leadingContent = { Glyph(icon) },
        supportingContent = { Text(state) },
        trailingContent = {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                VerticalDivider(Modifier.height(32.dp))
                Switch(on, onSwitch, Modifier.semantics { contentDescription = title })
            }
        },
        shapes = rowShapes(),
        colors = rowColors(),
    ) { Text(title) }
}

/** A row that is all switch, for what its [picture] shows. */
@Composable
internal fun SwitchRow(title: String, on: Boolean, picture: @Composable () -> Unit, onSwitch: (Boolean) -> Unit) {
    ListItem(
        on,
        onSwitch,
        Modifier.semantics { role = Role.Switch },
        leadingContent = picture,
        trailingContent = { Switch(on, null) },
        shapes = rowShapes(),
        colors = rowColors(),
    ) { Text(title) }
}

/** Something the person should know, with at most one thing to do about it. */
@Composable
internal fun Notice(text: String, modifier: Modifier = Modifier, @DrawableRes icon: Int = R.drawable.ic_info, title: String? = null, action: String? = null, onAction: () -> Unit = {}) {
    Surface(modifier.fillMaxWidth(), MaterialTheme.shapes.large, MaterialTheme.colorScheme.card, border = hairline()) {
        Column(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Glyph(icon)
                Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                    title?.let { Text(it, style = MaterialTheme.typography.titleMedium) }
                    val color = if (title == null) LocalContentColor.current else MaterialTheme.colorScheme.onSurfaceVariant
                    Text(text, color = color, style = MaterialTheme.typography.bodyMedium)
                }
            }
            action?.let { MainButton(it, Modifier.fillMaxWidth(), onClick = onAction) }
        }
    }
}

/** How far something is, from 0 to 1, with [label] for a screen reader. Without a [part] nobody knows how far. */
@Composable
internal fun ProgressBar(part: (() -> Float)?, label: String, modifier: Modifier = Modifier) {
    val named = modifier.semantics { contentDescription = label }
    val track = MaterialTheme.colorScheme.edge
    if (part == null) LinearProgressIndicator(named, trackColor = track) else LinearProgressIndicator(part, named, trackColor = track)
}

/** A sheet from the bottom with a title. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Sheet(title: String, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    // As high as what it holds: halfway up, its last rows would lie under the phone's own buttons.
    ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        // The sheet has a window of its own, whose bar Android would tint.
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        SideEffect { window?.isNavigationBarContrastEnforced = false }
        // As wide as the window it may lie under a camera, which it otherwise stands clear of.
        val free = ((LocalConfiguration.current.screenWidthDp.dp - BottomSheetDefaults.SheetMaxWidth) / 2).coerceAtLeast(0.dp)
        val safe = WindowInsets.safeDrawing.asPaddingValues()
        val direction = LocalLayoutDirection.current
        val start = (safe.calculateStartPadding(direction) - free).coerceAtLeast(0.dp)
        val end = (safe.calculateEndPadding(direction) - free).coerceAtLeast(0.dp)
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = start + PageSide, end = end + PageSide, bottom = 16.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            Text(title, Modifier.padding(horizontal = 8.dp).semantics { heading() }, style = MaterialTheme.typography.headlineSmallEmphasized)
            content()
        }
    }
}
