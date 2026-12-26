package dev.orither.ui

import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenu
import androidx.compose.material3.ExposedDropdownMenuAnchorType
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.orither.R
import dev.orither.feature.devices.Chosen
import dev.orither.feature.devices.Colour
import dev.orither.feature.devices.Form
import dev.orither.feature.devices.Known
import dev.orither.feature.devices.LONGEST
import dev.orither.feature.devices.NoPicture
import dev.orither.feature.devices.beside
import dev.orither.feature.devices.besides
import dev.orither.feature.devices.cropped
import dev.orither.feature.devices.look
import dev.orither.feature.devices.openPicture
import dev.orither.link.Peer
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json

/** What a computer is, with its picture, at the top of its own page. A tap changes them. */
@Composable
internal fun ComputerHead(computer: Peer, onChange: () -> Unit) {
    val known by looks().all.collectAsState()
    val look = (known[computer.id] ?: Known()).look
    val what = look.besides(computer.device.name)
    Surface(onChange, Modifier.fillMaxWidth(), shape = MaterialTheme.shapes.large, color = MaterialTheme.colorScheme.card, border = hairline()) {
        Row(Modifier.padding(16.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            ComputerPicture(computer, if (largeText()) 72.dp else 104.dp)
            Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                if (what.isNotEmpty()) Text(what, style = MaterialTheme.typography.titleMedium)
                if (look.system.isNotEmpty()) Marked(look.system, systemMark(look.distribution))
                Text(stringResource(R.string.look_title), Modifier.padding(top = 4.dp), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.labelLarge)
            }
            Glyph(R.drawable.ic_next, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** A few words with the sign of what they name. */
@Composable
private fun Marked(words: String, mark: Int?) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        mark?.let { Mark(it, 16.dp) }
        Text(words, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    }
}

/** A sign or a word, as large as another beside it however wide it is. */
@Composable
private fun Mark(mark: Int, size: Dp, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant) {
    val picture = painterResource(mark)
    val ratio = picture.intrinsicSize.run { width / height }
    androidx.compose.material3.Icon(picture, null, Modifier.size(size * kotlin.math.sqrt(ratio), size / kotlin.math.sqrt(ratio)), tint)
}

private val Form.words: Int
    @StringRes get() = when (this) {
        Form.DESKTOP -> R.string.form_desktop
        Form.LAPTOP -> R.string.form_laptop
        Form.MINI -> R.string.form_mini
        Form.ALL_IN_ONE -> R.string.form_all_in_one
        Form.TABLET -> R.string.form_tablet
        Form.VIRTUAL -> R.string.form_virtual
    }

private val Colour?.words: Int
    @StringRes get() = when (this) {
        null -> R.string.colour_none
        Colour.GRAPHITE -> R.string.colour_graphite
        Colour.SILVER -> R.string.colour_silver
        Colour.SAND -> R.string.colour_sand
        Colour.ROSE -> R.string.colour_rose
        Colour.VIOLET -> R.string.colour_violet
        Colour.BLUE -> R.string.colour_blue
        Colour.TEAL -> R.string.colour_teal
        Colour.GREEN -> R.string.colour_green
    }

/** Turning the phone keeps what was typed. */
private val ChosenSaver = Saver<Chosen, String>({ Json.encodeToString(it) }, { Json.decodeFromString(it) })

/** What a computer is called and looks like on this phone. */
@Composable
internal fun LookPage(computer: Peer, onBack: () -> Unit) {
    val looks = looks()
    val known = looks.all.collectAsState().value[computer.id] ?: Known()
    val said = known.said
    val asItWas = Chosen(name = computer.ownName, maker = said?.maker, model = said?.model, form = said?.form)
    var draft by rememberSaveable(computer.id, stateSaver = ChosenSaver) {
        mutableStateOf(known.chosen.run { copy(name = name ?: asItWas.name, maker = maker ?: asItWas.maker, model = model ?: asItWas.model, form = form ?: asItWas.form) })
    }
    val chosen = draft.beside(computer.ownName, said)
    var file by rememberSaveable { mutableStateOf<Uri?>(null) }
    var problem by rememberSaveable { mutableStateOf<Int?>(null) }
    val choose = rememberLauncherForActivityResult(PickVisualMedia()) { picked ->
        problem = null
        picked?.let { file = it }
    }
    file?.let { uri ->
        BackHandler { file = null }
        CropPage(
            uri,
            onBack = { file = null },
            onProblem = {
                problem = it
                file = null
            },
        ) { name ->
            draft = draft.copy(picture = name)
            file = null
        }
        return
    }
    Page(stringResource(R.string.look_title), onBack = onBack) {
        section {
            Box(Modifier.fillMaxWidth().padding(bottom = 8.dp), Alignment.Center) {
                LookPicture(Known(said, chosen).look, if (lowScreen()) 104.dp else 144.dp)
            }
            Field(R.string.look_name, draft.name) { draft = draft.copy(name = it) }
            MakerField(draft.maker) { draft = draft.copy(maker = it) }
            Field(R.string.look_model, draft.model, ImeAction.Done) { draft = draft.copy(model = it) }
        }
        section(beside = true) {
            if (draft.picture == null) {
                Heading(stringResource(R.string.look_form))
                Choices(Form.entries.size, FORM_CHOICE) {
                    Form.entries.forEach { form ->
                        Choice(form.words, form == (draft.form ?: Form.DESKTOP), onPick = { draft = draft.copy(form = form) }) {
                            LookPicture(Known(said, chosen.copy(form = form)).look, 44.dp)
                        }
                    }
                }
                Heading(stringResource(R.string.look_colour))
                Choices(1 + Colour.entries.size, COLOUR_CHOICE) {
                    (listOf<Colour?>(null) + Colour.entries).forEach { colour ->
                        Choice(colour.words, colour == draft.colour, onPick = { draft = draft.copy(colour = colour) }) {
                            Box(Modifier.size(28.dp).background(colour?.let(::swatch) ?: MaterialTheme.colorScheme.primary, CircleShape))
                        }
                    }
                }
            }
            QuietButton(stringResource(if (draft.picture == null) R.string.look_picture else R.string.look_picture_other), Modifier.fillMaxWidth(), R.drawable.ic_image) {
                choose.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly))
            }
            if (draft.picture != null) QuietButton(stringResource(R.string.look_drawing), Modifier.fillMaxWidth()) { draft = draft.copy(picture = null) }
            problem?.let { Notice(stringResource(it), icon = R.drawable.ic_warning) }
        }
        section(beside = true) {
            Text(stringResource(R.string.look_about), Modifier.padding(horizontal = 8.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            MainButton(stringResource(R.string.look_save), Modifier.fillMaxWidth()) {
                looks.choose(computer.id, chosen)
                onBack()
            }
            if (chosen != Chosen()) PlainButton(stringResource(R.string.look_back), Modifier.fillMaxWidth()) { draft = asItWas }
        }
    }
}

@Composable
private fun Field(@StringRes label: Int, value: String?, next: ImeAction = ImeAction.Next, onChange: (String) -> Unit) {
    OutlinedTextField(
        value.orEmpty(),
        { onChange(it.take(LONGEST)) },
        Modifier.fillMaxWidth(),
        label = { Text(stringResource(label)) },
        singleLine = true,
        shape = MaterialTheme.shapes.medium,
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Words, autoCorrectEnabled = false, imeAction = next),
    )
}

/** A maker, typed or picked from those that are known. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MakerField(value: String?, onChange: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    var typed by remember { mutableStateOf(false) }
    val found = makersLike(if (typed) value.orEmpty() else "")
    ExposedDropdownMenuBox(open, { now ->
        open = now
        if (now) typed = false
    }) {
        OutlinedTextField(
            value.orEmpty(),
            {
                onChange(it.take(LONGEST))
                typed = true
                open = true
            },
            Modifier.fillMaxWidth().menuAnchor(ExposedDropdownMenuAnchorType.PrimaryEditable),
            label = { Text(stringResource(R.string.look_maker)) },
            singleLine = true,
            shape = MaterialTheme.shapes.medium,
            trailingIcon = { makerOf(value.orEmpty())?.mark?.let { Box(Modifier.padding(end = 12.dp)) { Mark(it, 20.dp) } } },
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Words, autoCorrectEnabled = false, imeAction = ImeAction.Next),
        )
        ExposedDropdownMenu(open && found.isNotEmpty(), { open = false }, Modifier.heightIn(max = 280.dp), containerColor = MaterialTheme.colorScheme.control, shape = MaterialTheme.shapes.medium) {
            found.forEach { maker ->
                DropdownMenuItem(
                    { Text(maker.name) },
                    {
                        onChange(maker.name)
                        open = false
                    },
                    trailingIcon = maker.mark?.let { { Mark(it, 20.dp) } },
                )
            }
        }
    }
}

/** [count] choices, each [width] wide, in rows of much the same length, so that none is left alone on the last. */
@Composable
private fun Choices(count: Int, width: Dp, all: @Composable () -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
        val fit = ((maxWidth + 4.dp) / (width + 4.dp)).toInt().coerceAtLeast(1)
        val rows = (count + fit - 1) / fit
        FlowRow(Modifier.selectableGroup(), Arrangement.spacedBy(4.dp), Arrangement.spacedBy(4.dp), maxItemsInEachRow = (count + rows - 1) / rows) { all() }
    }
}

/** How wide a choice is: its picture and the room around it. */
private val FORM_CHOICE = 64.dp
private val COLOUR_CHOICE = 48.dp

/** One of several pictures to choose from. What it shows is said by [words]. */
@Composable
private fun Choice(@StringRes words: Int, chosen: Boolean, onPick: () -> Unit, picture: @Composable () -> Unit) {
    val label = stringResource(words)
    val shape = MaterialTheme.shapes.medium
    val scheme = MaterialTheme.colorScheme
    Box(
        Modifier
            .clip(shape)
            .background(if (chosen) scheme.control else Color.Transparent)
            .border(2.dp, if (chosen) scheme.primary else Color.Transparent, shape)
            .selectable(chosen, role = Role.RadioButton, onClick = onPick)
            .semantics { contentDescription = label }
            .padding(10.dp),
        Alignment.Center,
    ) { picture() }
}

/** How far one step of a screen reader's moves the picture, in parts of the window. */
private const val STEP = 0.1f

/** The part of a picture that is used: dragged and enlarged under a square window. */
@Composable
private fun CropPage(uri: Uri, onBack: () -> Unit, onProblem: (Int) -> Unit, onUse: (String) -> Unit) {
    val context = LocalContext.current
    val looks = looks()
    val scope = rememberCoroutineScope()
    var picture by remember(uri) { mutableStateOf<Bitmap?>(null) }
    var view by remember(uri) { mutableStateOf(View()) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(uri) {
        try {
            picture = openPicture(context.contentResolver, uri)
        } catch (no: NoPicture) {
            onProblem(no.words)
        }
    }
    Page(stringResource(R.string.crop_title), onBack = onBack) {
        section {
            val shown = picture
            BoxWithConstraints(Modifier.fillMaxWidth(), Alignment.Center) {
                val side = minOf(maxWidth, if (lowScreen()) 220.dp else 360.dp)
                if (shown == null) Box(Modifier.size(side), Alignment.Center) { CircularProgressIndicator() } else Stage(shown, view, side) { view = it }
            }
            Text(stringResource(R.string.crop_about), Modifier.fillMaxWidth().padding(horizontal = 8.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyMedium)
        }
        section(beside = true) {
            val shown = picture
            val label = stringResource(R.string.crop_size)
            Slider(
                ln(view.zoom) / ln(MOST_ZOOM),
                { to -> shown?.let { view = view.zoomed(it.extent, MOST_ZOOM.pow(to)) } },
                Modifier.padding(horizontal = 8.dp).semantics { contentDescription = label },
                enabled = shown != null,
                colors = SliderDefaults.colors(inactiveTrackColor = MaterialTheme.colorScheme.edge),
            )
            MainButton(stringResource(R.string.crop_use), Modifier.fillMaxWidth()) {
                if (shown == null || busy) return@MainButton
                busy = true
                scope.launch {
                    val (left, top, side) = view.square(shown.extent)
                    onUse(withContext(Dispatchers.IO) { looks.keep(cropped(shown, left, top, side)) })
                }
            }
        }
    }
}

private val Bitmap.extent get() = Extent(width, height)

/** So much of the stage is around the window on each side. */
private const val AROUND = 0.08f

@Composable
private fun Stage(picture: Bitmap, view: View, side: Dp, onView: (View) -> Unit) {
    val now by rememberUpdatedState(view)
    val image = remember(picture) { picture.asImageBitmap() }
    val moves = listOf(R.string.crop_left to (-STEP to 0f), R.string.crop_right to (STEP to 0f), R.string.crop_up to (0f to -STEP), R.string.crop_down to (0f to STEP))
        .map { (words, by) -> stringResource(words) to by }
    val label = stringResource(R.string.crop_about)
    Canvas(
        Modifier
            .size(side)
            .clip(MaterialTheme.shapes.large)
            .background(Color(0xFF0F0F0F))
            .clipToBounds()
            .semantics {
                contentDescription = label
                customActions = moves.map { (words, by) ->
                    CustomAccessibilityAction(words) {
                        onView(now.moved(picture.extent, by.first, by.second))
                        true
                    }
                }
            }
            .pointerInput(picture) {
                detectTransformGestures { centre, pan, zoom, _ ->
                    val window = size.width * (1 - 2 * AROUND)
                    val larger = now.zoomed(picture.extent, now.zoom * zoom, (centre.x - size.width / 2f) / window, (centre.y - size.height / 2f) / window)
                    onView(larger.moved(picture.extent, pan.x / window, pan.y / window))
                }
            },
    ) {
        val window = size.width * (1 - 2 * AROUND)
        val shorter = minOf(picture.width, picture.height)
        val (width, height) = picture.width * window / shorter * view.zoom to picture.height * window / shorter * view.zoom
        val at = IntOffset((size.width / 2 - view.x * width).roundToInt(), (size.height / 2 - view.y * height).roundToInt())
        drawImage(image, dstOffset = at, dstSize = IntSize(width.roundToInt(), height.roundToInt()))
        // Clear where the picture stays, and dark around it, in the corners too.
        val inside = RoundRect(Rect(Offset(size.width * AROUND, size.height * AROUND), Size(window, window)), CornerRadius(OWN_CORNER * window))
        val mask = Path().apply {
            fillType = PathFillType.EvenOdd
            addRect(Rect(Offset.Zero, size))
            addRoundRect(inside)
        }
        drawPath(mask, Color.Black.copy(alpha = 0.6f))
        drawPath(Path().apply { addRoundRect(inside) }, Color.White.copy(alpha = 0.6f), style = Stroke(1.dp.toPx()))
    }
}
