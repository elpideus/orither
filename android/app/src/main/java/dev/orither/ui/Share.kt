package dev.orither.ui

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.orither.R
import dev.orither.feature.share.End
import dev.orither.feature.share.Lot
import dev.orither.feature.share.about
import dev.orither.feature.share.words
import dev.orither.link.Peer
import kotlinx.coroutines.delay

/** How long "Sent" shows before the sheet goes away by itself. */
private const val SENT_SHOWN_MS = 1_500L

/** What is quicker than this needs no sheet, which would only flash. */
private const val QUICK_MS = 350L

/**
 * Sending to a computer, over the app it was shared from: first which computer takes it, then, while it is
 * [going], how far [lot] is. [computers] is null until they are known, and there were
 * so many [before].
 */
@Composable
internal fun ShareSheet(
    lot: Lot?,
    going: Boolean,
    files: Int,
    link: Boolean,
    computers: List<Peer>?,
    before: Int,
    chosen: String?,
    onPick: (Peer) -> Unit,
    onCancel: () -> Unit,
    onClose: () -> Unit,
) {
    val over = going && (lot == null || lot.end == End.SENT || lot.end == End.CANCELLED)
    LaunchedEffect(over) {
        if (!over) return@LaunchedEffect
        if (lot?.end == End.SENT) delay(SENT_SHOWN_MS)
        onClose()
    }
    // Picked here, the sheet is there already.
    var shows by remember { mutableStateOf(!going || lot?.before == null) }
    LaunchedEffect(Unit) {
        delay(QUICK_MS)
        shows = true
    }
    if (!shows) return
    val title = when {
        going -> lot?.words(LocalContext.current).orEmpty()
        files > 0 -> stringResource(R.string.share_files_to, pluralStringResource(R.plurals.share_files, files, files))
        link -> stringResource(R.string.share_link_to)
        else -> stringResource(R.string.share_text_to)
    }
    Sheet(title, onClose) {
        when {
            going -> lot?.let { Going(it, onCancel, onClose) }
            computers == null -> ComputersComing(before)
            computers.isEmpty() -> Text(stringResource(R.string.handoff_none), Modifier.padding(horizontal = 8.dp))
            else -> ComputerChoice(computers, chosen, onPick, away = stringResource(R.string.share_away))
        }
    }
}

@Composable
private fun Going(lot: Lot, onCancel: () -> Unit, onClose: () -> Unit) {
    if (lot.end == null) {
        val progress = stringResource(R.string.share_progress)
        // The file's name, once one goes.
        if (lot.name.isNotEmpty()) Text(
            lot.name,
            Modifier.padding(horizontal = 8.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.MiddleEllipsis,
            style = MaterialTheme.typography.bodyMedium,
        )
        ProgressBar({ lot.part }.takeIf { lot.part > 0f }, progress, Modifier.fillMaxWidth().padding(horizontal = 8.dp))
        QuietButton(stringResource(R.string.cancel), Modifier.fillMaxWidth(), onClick = onCancel)
    } else if (lot.end == End.FAILED || lot.end == End.CALLED_OFF) {
        Notice(lot.about(LocalContext.current) ?: stringResource(R.string.share_failed_about), Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        QuietButton(stringResource(R.string.close), Modifier.fillMaxWidth(), onClick = onClose)
    }
}
