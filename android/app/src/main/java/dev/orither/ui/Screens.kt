package dev.orither.ui

import android.view.HapticFeedbackConstants
import android.view.SurfaceView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import dev.orither.R
import dev.orither.feature.input.KeyCatcher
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
        RemoteInput(peerId) { view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK) }
    }
    val trackpad = remember(input) { Trackpad(input) }
    // The keyboard waits until the bar's button asks for it.
    val catcher = remember(input) { KeyCatcher(view.context, input).apply { dismiss() } }
    var zooming by remember(trackpad) { mutableStateOf(false) }
    val typing = WindowInsets.isImeVisible
    BackHandler(onBack = onClose)
    LaunchedEffect(input) { input.stayOpen() }
    LaunchedEffect(viewer) { viewer.open() }
    DisposableEffect(viewer) {
        input.onElsewhere = catcher::forget
        onDispose {
            input.releaseKeys()
            catcher.dismiss()
            viewer.close()
        }
    }
    val touched = {
        if (viewer.problem != null) viewer.retry()
        if (input.problem != null) scope.launch { input.open(ask = true) }
    }
    val note = when {
        peer?.online == false -> stringResource(R.string.remote_offline)
        viewer.problem != null -> viewer.problem
        viewer.waiting -> stringResource(R.string.screens_waiting)
        input.problem != null -> input.problem
        !viewer.playing -> stringResource(R.string.screens_starting)
        else -> null
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .safeDrawingPadding()
            .padding(horizontal = 8.dp, vertical = 6.dp),
        Arrangement.spacedBy(6.dp),
    ) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            IconButton(onClose, Modifier.focusProperties { canFocus = false }) {
                Glyph(R.drawable.ic_close, size = 22.dp)
            }
            Row(
                Modifier.weight(1f).horizontalScroll(rememberScrollState()),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) {
                if (viewer.screens.size > 1) {
                    viewer.screens.forEachIndexed { index, screen ->
                        Pick(index, screen.name, chosen = index == viewer.shown) { viewer.show(index) }
                    }
                } else {
                    Text(peer?.device?.name.orEmpty(), color = Palette.Text, style = MaterialTheme.typography.titleSmall, maxLines = 1)
                }
            }
            if (input.canZoom) {
                Toggle(stringResource(R.string.remote_zoom), R.drawable.ic_zoom, on = zooming) {
                    zooming = !zooming
                    trackpad.zooming = zooming
                }
            }
            Toggle(stringResource(R.string.screens_keyboard), R.drawable.ic_keyboard, on = typing) {
                if (typing) catcher.dismiss() else catcher.summon()
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
            val (width, height) = viewer.size ?: (16 to 9)
            AndroidView(
                factory = { context -> SurfaceView(context).apply { holder.addCallback(viewer) } },
                modifier = Modifier.aspectRatio(width.coerceAtLeast(1) / height.coerceAtLeast(1).toFloat()),
            )
            AndroidView({ catcher }, Modifier.size(1.dp))
            note?.let {
                Text(
                    it,
                    Modifier
                        .padding(24.dp)
                        .background(Palette.Surface.copy(alpha = 0.9f), Shapes.Card)
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    color = Palette.Text,
                    style = MaterialTheme.typography.bodyMedium,
                    textAlign = TextAlign.Center,
                )
            }
            // Above the picture, so that the surface never takes the touches.
            Box(
                Modifier
                    .matchParentSize()
                    .trackpad(trackpad, touched)
                    .semantics { contentDescription = "Trackpad" },
            )
        }
        if (typing) Keys(input)
    }
}

/** A screen's number, which shows that screen. */
@Composable
private fun Pick(index: Int, name: String?, chosen: Boolean, onClick: () -> Unit) {
    val label = stringResource(R.string.screens_screen, index + 1)
    Surface(
        onClick = onClick,
        modifier = Modifier
            .height(40.dp)
            .width(44.dp)
            .focusProperties { canFocus = false }
            .semantics {
                contentDescription = if (name != null) "$label, $name" else label
                role = Role.Tab
                selected = chosen
            },
        shape = Shapes.Small,
        color = if (chosen) Palette.Accent else Palette.Surface,
        contentColor = if (chosen) Palette.OnAccent else Palette.Text,
        border = BorderStroke(1.dp, Palette.Border),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text("${index + 1}", style = MaterialTheme.typography.labelLarge)
        }
    }
}
