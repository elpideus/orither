package dev.orither.feature.screen

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.res.stringResource
import dev.orither.R
import dev.orither.link.Link
import dev.orither.link.LinkService
import dev.orither.link.Peer
import dev.orither.ui.ComputerChoice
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
        setContent {
            val peers by Link.peers.collectAsState()
            val ready by Link.ready.collectAsState()
            val target = remember(peers) { HandoffTile.target(this)?.id }
            OritherTheme {
                Sheet(stringResource(R.string.handoff_pick), onDismiss = ::finishAndRemoveTask) {
                    if (ready && peers.isEmpty()) Text(stringResource(R.string.handoff_none), style = MaterialTheme.typography.bodyLarge)
                    ComputerChoice(peers, target, ::send)
                }
            }
        }
    }

    private fun send(peer: Peer) {
        // Gone first, since the computer asks right away which app is in front.
        finishAndRemoveTask()
        HandoffTile.send(this, peer)
    }
}
