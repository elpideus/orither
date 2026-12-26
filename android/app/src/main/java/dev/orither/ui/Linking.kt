package dev.orither.ui

import android.content.Intent
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.orither.R
import dev.orither.feature.access.Need
import dev.orither.link.Peer
import dev.orither.ui.guide.NOTICES
import dev.orither.ui.guide.left
import dev.orither.ui.guide.stepsFor
import kotlinx.coroutines.delay

/** A cable that was just plugged in gives power a moment before its computer answers. */
private const val ANSWERS_MS = 6_000L

/** From here on, a computer that shows nothing has no Orither open, or an older one. */
private const val PATIENCE_MS = 25_000L

/** How long after the last change the computer may still be turning things on. */
private const val TURNS_ON_MS = 30_000L

/**
 * No computer yet, or [another] one: the cable is the only way to link, and Orither on the computer
 * leads through it, so all there is to say is to plug in, and then where to look.
 */
@Composable
internal fun PlugIn(another: Boolean, onBack: (() -> Unit)?) {
    PlugPage(
        stringResource(if (another) R.string.plug_in_another else R.string.plug_in_title),
        stringResource(R.string.plug_in_about),
        top = { Box(Modifier.padding(4.dp)) { onBack?.let { BackButton(it) } } },
        bottom = { GetComputerApp() },
    )
}

/** Asks for the cable, for what [title] and [text] say, and once it is in sends the person to the computer. */
@Composable
internal fun PlugPage(title: String, text: String, top: @Composable () -> Unit, bottom: @Composable () -> Unit) {
    val backend = LocalBackend.current
    val plug by backend.plug.collectAsState(Plug.OUT)
    val long by produceState(false, plug) {
        value = false
        delay(if (plug == Plug.IN) PATIENCE_MS else ANSWERS_MS)
        value = true
    }
    Focused(top = top, picture = { CableDrawing(plug == Plug.IN, Modifier.drawing()) }, bottom = bottom) {
        if (!crowded()) CableDrawing(plug == Plug.IN, Modifier.drawing())
        AnimatedContent(plug == Plug.IN, transitionSpec = { swap() }, label = "plug") { plugged ->
            Column(Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(16.dp)) {
                if (plugged) {
                    Centred(stringResource(R.string.plugged_title), stringResource(R.string.plugged_about))
                    if (long) Centred(null, stringResource(R.string.plugged_nothing))
                } else {
                    Centred(title, text)
                    if (long && plug == Plug.CHARGES) Centred(null, stringResource(R.string.plug_charges))
                }
            }
        }
    }
}

private fun Modifier.drawing() = padding(top = 24.dp, bottom = 16.dp).widthIn(max = 420.dp).fillMaxWidth()

/** Where the computer's half comes from, for somebody who began on the phone. A tap sends the address on. */
@Composable
private fun GetComputerApp() {
    val context = LocalContext.current
    val address = stringResource(R.string.computer_app_address)
    Group {
        row {
            NavRow(
                stringResource(R.string.computer_app_title),
                about = address,
                icon = R.drawable.ic_computer,
                trailing = { Glyph(R.drawable.ic_share, label = stringResource(R.string.computer_app_send)) },
            ) {
                val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "https://$address")
                context.startActivity(Intent.createChooser(send, null))
            }
        }
    }
}

@Composable
private fun Centred(title: String?, text: String?, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
        title?.let {
            Text(it, Modifier.semantics { heading() }, style = (if (lowScreen()) MaterialTheme.typography.headlineSmallEmphasized else MaterialTheme.typography.headlineLargeEmphasized).copy(lineBreak = LineBreak.Heading), textAlign = TextAlign.Center)
        }
        text?.let {
            Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge.copy(lineBreak = LineBreak.Heading), textAlign = TextAlign.Center)
        }
    }
}

/**
 * [computer] was just linked: what most people see of Orither first. It says what works now, and at
 * most one thing that is left to do. The computer links before its last step, so the rest can still
 * come on while this shows.
 */
@Composable
internal fun Linked(computer: Peer, onDone: () -> Unit, onTurnOn: () -> Unit) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val access by backend.access.collectAsState()
    val plug by backend.plug.collectAsState(Plug.OUT)
    val settled by produceState(false, access) {
        value = false
        delay(TURNS_ON_MS)
        value = true
    }
    val coming = Thing.entries.filter { plug == Plug.IN && !settled && it.switchable && access.wantsHelper(it) }
    val works = Thing.entries.filter { it.switchable && access.standing(it).works }
    // The computer's last step: whether it may start the helper on this Wi-Fi after a restart.
    val waits = access.any { Need.NETWORK in it.missing }
    var waited by remember { mutableStateOf(waits) }
    LaunchedEffect(waits) { waited = waited || waits }
    val left = access.left() + ownNeeds() - memory.skipped
    val more = stepsFor(left).isNotEmpty()
    Focused(
        picture = { Orbit(192.dp) },
        bottom = {
            if (more) {
                Text(leftWords(access.lacking(left).map { it.title } + listOfNotNull(R.string.settings_notices.takeIf { NOTICES in left })), style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
                MainButton(stringResource(R.string.turn_on), Modifier.fillMaxWidth(), onClick = onTurnOn)
                PlainButton(stringResource(R.string.not_now), onClick = onDone)
            } else {
                MainButton(stringResource(R.string.linked_done), Modifier.fillMaxWidth(), onClick = onDone)
            }
        },
    ) {
        if (!crowded()) Orbit(192.dp, Modifier.align(Alignment.CenterHorizontally).padding(top = 16.dp))
        Centred(
            stringResource(R.string.linked_with, computer.device.name),
            stringResource(
                when {
                    coming.isNotEmpty() || waits && plug == Plug.IN && !settled -> R.string.linked_keep_cable
                    plug == Plug.IN && access.none { it.missing.any(::isForCable) } -> R.string.linked_unplug
                    else -> R.string.linked_about
                },
            ),
        )
        Works(
            Thing.entries.filter { it in works || it in coming || it == Thing.CONNECTED && (waits || waited) },
            on = { it in works || it == Thing.CONNECTED && !waits },
        )
    }
}

/** What works now, ticked off one after the other as the computer settles above. */
@Composable
private fun Works(things: List<Thing>, on: (Thing) -> Boolean) {
    if (things.isEmpty()) return
    val columns = if (largeText()) 1 else 2
    Column(Modifier.fillMaxWidth().padding(top = 8.dp)) {
        Heading(stringResource(R.string.linked_works))
        things.chunked(columns).forEachIndexed { line, pair ->
            Row(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(16.dp)) {
                pair.forEachIndexed { column, thing -> Ticked(thing, on(thing), line * columns + column, Modifier.weight(1f)) }
                if (pair.size < columns) Spacer(Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun Ticked(thing: Thing, on: Boolean, place: Int, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val tick = remember { Animatable(0f) }
    var first by remember { mutableStateOf(true) }
    LaunchedEffect(on) {
        if (first) delay(TICKS_AFTER_MS + place * TICKS_EACH_MS)
        first = false
        tick.animateTo(if (on) 1f else 0f, spring(dampingRatio = 0.6f, stiffness = 500f))
    }
    val notYet = stringResource(R.string.linked_not_yet)
    Row(
        modifier.heightIn(min = 36.dp).semantics(mergeDescendants = true) { if (!on) stateDescription = notYet },
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp), Alignment.Center) {
            if (!on) Box(Modifier.size(12.dp).border(1.5.dp, scheme.outline, CircleShape))
            Glyph(
                R.drawable.ic_check,
                Modifier.graphicsLayer {
                    scaleX = tick.value
                    scaleY = tick.value
                    alpha = tick.value.coerceIn(0f, 1f)
                },
                scheme.primary,
                20.dp,
            )
        }
        Text(stringResource(thing.title), color = if (on) scheme.onSurface else scheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
    }
}

/** The ticks begin as the computer settles into its place (Orbit.kt). */
private const val TICKS_AFTER_MS = 500L
private const val TICKS_EACH_MS = 45L

/** What is left, by name as long as that is short. */
@Composable
private fun leftWords(things: List<Int>): String {
    val names = things.map { stringResource(it) }.joinToString()
    return when (things.size) {
        0 -> stringResource(R.string.left_more)
        in 1..SHORT -> pluralStringResource(R.plurals.linked_left, things.size, things.size, names)
        else -> pluralStringResource(R.plurals.linked_left_many, things.size, things.size)
    }
}

private const val SHORT = 3
