package dev.orither.ui

import android.view.HapticFeedbackConstants
import android.view.SurfaceView
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleStartEffect
import dev.orither.R
import dev.orither.feature.input.KeyCatcher
import dev.orither.feature.input.OverLink
import dev.orither.feature.input.RemoteInput
import dev.orither.feature.input.Trackpad
import dev.orither.feature.input.trackpad
import dev.orither.feature.monitor.ScreenViewer
import dev.orither.link.Link
import kotlinx.coroutines.launch

/**
 * A computer's screens on the phone, one at a time, and the phone as its trackpad over them:
 * the picture is fitted to the phone, a finger anywhere on it moves the computer's pointer as on
 * a laptop's touchpad, and the keyboard comes up from the bar when wanted. The numbers on the
 * bar pick a screen.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ComputerScreens(peerId: String, onClose: () -> Unit) {
    val peers by Link.peers.collectAsState()
    val peer = peers.firstOrNull { it.id == peerId }
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val viewer = remember(peerId) { ScreenViewer(peerId) }
    val input = remember(peerId) {
        RemoteInput(OverLink(peerId)) { view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK) }
    }
    val trackpad = remember(input) { Trackpad(input) }
    // The keyboard waits until the bar's button asks for it.
    val catcher = remember(input) { KeyCatcher(view.context, input).apply { dismiss() } }
    var zooming by remember(trackpad) { mutableStateOf(false) }
    val typing = WindowInsets.isImeVisible
    StaysOpen(input)
    LifecycleStartEffect(viewer) {
        viewer.seen()
        onStopOrDispose { viewer.unseen() }
    }
    DisposableEffect(viewer) {
        input.onElsewhere = catcher::forget
        onDispose {
            input.releaseKeys()
            viewer.close()
        }
    }
    // It said that it takes no input while it asks. It does as soon as somebody answered.
    LaunchedEffect(viewer.waiting) { if (!viewer.waiting && input.problem != null) input.open(ask = false) }
    val touched = {
        if (viewer.problem != null) viewer.retry()
        if (input.problem != null) scope.launch { input.open(ask = true) }
    }
    val note = when {
        peer?.online == false -> stringResource(R.string.tool_offline)
        viewer.problem != null -> againAfter(viewer.problem)
        viewer.waiting -> stringResource(R.string.screens_waiting)
        input.problem != null -> whyNoInput(input.problem)
        else -> null
    }

    val (width, height) = viewer.size ?: (16 to 9)
    val shape = width.coerceAtLeast(1) / height.coerceAtLeast(1).toFloat()
    val window = LocalConfiguration.current
    val side = largerBesideBar(window.screenWidthDp.toFloat(), window.screenHeightDp.toFloat(), TOOL_BAR.value, shape)
    WithoutBars(lowScreen(), buttons = true)
    val zoom = {
        zooming = !zooming
        trackpad.zooming = zooming
    }
    val keyboard = { if (typing) catcher.dismiss() else catcher.summon() }
    val picks: @Composable () -> Unit = {
        viewer.screens.forEachIndexed { index, screen -> Pick(index, screen.name, chosen = index == viewer.shown) { viewer.show(index) } }
    }
    val several = viewer.screens.size > 1
    ToolFrame(
        side,
        bar = {
            if (side) {
                SideBar(
                    6.dp,
                    onClose,
                    middle = { Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(6.dp)) { if (several) picks() } },
                ) {
                    IconToggle(stringResource(R.string.tool_zoom), R.drawable.ic_zoom, on = zooming, onClick = zoom)
                    IconToggle(stringResource(R.string.screens_keyboard), R.drawable.ic_keyboard, on = typing, onClick = keyboard)
                }
            } else {
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                    CloseTool(onClose)
                    if (several) {
                        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(6.dp)) { picks() }
                    } else {
                        Text(peer?.device?.name.orEmpty(), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Toggle(stringResource(R.string.tool_zoom), R.drawable.ic_zoom, on = zooming, onClick = zoom)
                    Toggle(stringResource(R.string.screens_keyboard), R.drawable.ic_keyboard, on = typing, onClick = keyboard)
                }
            }
        },
        keys = { if (typing) Keys(input, side) },
        Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.page)
            .safeDrawingPadding()
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Box(contentAlignment = Alignment.Center) {
            AndroidView(
                factory = { context -> SurfaceView(context).apply { holder.addCallback(viewer) } },
                modifier = Modifier.aspectRatio(shape),
            )
            // Without words the picture is on its way, and nobody has to do anything for it.
            if (note == null && !viewer.playing) {
                Skeleton(stringResource(R.string.screens_starting), Modifier.aspectRatio(shape)) { Bone(Modifier.fillMaxSize(), RectangleShape) }
            }
            AndroidView({ catcher }, Modifier.size(1.dp))
            note?.let {
                Surface(Modifier.padding(24.dp).widthIn(max = 420.dp), MaterialTheme.shapes.large, MaterialTheme.colorScheme.control, border = hairline()) {
                    Text(it, Modifier.padding(horizontal = 20.dp, vertical = 16.dp), style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center)
                }
            }
            val pad = stringResource(R.string.trackpad)
            // Above the picture, so that the surface never takes the touches.
            Box(
                Modifier
                    .matchParentSize()
                    .trackpad(trackpad, touched)
                    .semantics { contentDescription = pad },
            )
        }
    }
}

/** What went wrong, and that a tap tries again. */
@Composable
internal fun againAfter(problem: String?) = "${withoutTap(problem.orEmpty())}\n\n${stringResource(R.string.tap_again)}"

/** [problem] without what a tap does, which some of the computer's own words end with. */
internal fun withoutTap(problem: String) = problem.replace(TAP, "")

private val TAP = Regex("""\s*Tap to [^.]+\.$""")

/** Why the computer takes no input, and that a tap tries again where that helps. */
@Composable
internal fun whyNoInput(problem: String?) = if (tapHelps(problem.orEmpty())) againAfter(problem) else problem.orEmpty()

/**
 * Whether a tap may undo [problem], which keeps the computer from taking input. The computer ends its
 * sentence with it then. What is no sentence is the link's own word, such as "connection lost".
 */
internal fun tapHelps(problem: String) = TAP.containsMatchIn(problem) || !problem.endsWith(".")

/** A screen's number, which shows that screen. */
@Composable
private fun Pick(index: Int, name: String?, chosen: Boolean, onClick: () -> Unit) {
    val label = stringResource(R.string.screens_screen, index + 1)
    Surface(
        onClick = onClick,
        modifier = Modifier
            .size(48.dp)
            .focusProperties { canFocus = false }
            .semantics {
                contentDescription = if (name != null) "$label, $name" else label
                role = Role.Tab
                selected = chosen
            },
        shape = MaterialTheme.shapes.large,
        color = if (chosen) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.control,
        border = hairline(lit = chosen),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text("${index + 1}", style = MaterialTheme.typography.labelLarge)
        }
    }
}
