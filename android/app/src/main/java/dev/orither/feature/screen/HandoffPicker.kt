package dev.orither.feature.screen

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.res.stringResource
import dev.orither.R
import dev.orither.link.Link
import dev.orither.link.LinkService
import dev.orither.link.Peer
import dev.orither.ui.ComputerChoice
import dev.orither.ui.ComputersComing
import dev.orither.ui.OritherTheme
import dev.orither.ui.edgeToEdge
import dev.orither.ui.Sheet

/**
 * Chooses the computer that takes the app in front, on a long press of
 * [HandoffTile]. It has a task of its own, so that once it closes the app under
 * it is the one in front again, and not Orither.
 */
class HandoffPicker : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        edgeToEdge()
        LinkService.start(this)
        // Read only where the link is still on its way up.
        val before = if (Link.ready.value) 0 else Link.before(this)?.size ?: 1
        setContent {
            val peers by Link.peers.collectAsState()
            val ready by Link.ready.collectAsState()
            val target = remember(peers) { HandoffTile.target(this)?.id }
            OritherTheme {
                HandoffSheet(peers.takeIf { ready }, before, target, onDismiss = ::finishAndRemoveTask, onPick = ::send)
            }
        }
    }

    private fun send(peer: Peer) {
        // Gone first, since the computer asks right away which app is in front.
        finishAndRemoveTask()
        HandoffTile.send(this, peer)
    }
}

/** The [computers] an app can go to, or null until they are known; there were so many [before]. [target] is where a tap on the tile would send it. */
@Composable
internal fun HandoffSheet(computers: List<Peer>?, before: Int, target: String?, onDismiss: () -> Unit, onPick: (Peer) -> Unit) {
    Sheet(stringResource(R.string.handoff_pick), onDismiss) {
        when {
            computers == null -> ComputersComing(before)
            computers.isEmpty() -> Text(stringResource(R.string.handoff_none), style = MaterialTheme.typography.bodyLarge)
            else -> ComputerChoice(computers, target, onPick)
        }
    }
}
