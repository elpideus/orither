package dev.orither.feature.share

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.lifecycleScope
import dev.orither.R
import dev.orither.feature.screen.HandoffTile
import dev.orither.link.Link
import dev.orither.link.LinkService
import dev.orither.link.Peer
import dev.orither.ui.OritherTheme
import dev.orither.ui.edgeToEdge
import dev.orither.ui.ShareSheet
import kotlinx.coroutines.Job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch

/**
 * Sends what another app shares to a computer: the one that was tapped in Android's own menu, or the one the
 * person picks here. Without either tap nothing goes, since any app can open this. Files show how far they are;
 * a link opens on the computer, and other text goes to its clipboard. It lies over the other app, in a task of
 * its own.
 */
class ShareActivity : ComponentActivity() {
    private val sharing by lazy { Sharing.of(this) }
    private var shared by mutableStateOf(Shared(emptyList()))

    /** Whether it is settled whom it goes to, and this shows how far it is. */
    private var going by mutableStateOf(false)

    /** Files that are being opened, by the leave to read them that this screen got. */
    private var opening = emptyList<Job>()
    private var closing: Job? = null

    /** Counts the sheets: one that was closed does not show again. */
    private var sheet by mutableIntStateOf(0)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        edgeToEdge()
        LinkService.start(this)
        val targets = Targets.of(this)
        take(intent)
        // One tap sends once, also when Android makes this screen anew.
        if (savedInstanceState == null) sendTapped() else going = savedInstanceState.getBoolean(GOING)
        // Read only where the link is still on its way up.
        val before = if (Link.ready.value) 0 else Link.before(this)?.size ?: 1
        setContent {
            val ready by Link.ready.collectAsState()
            val peers by Link.peers.collectAsState()
            val lot by sharing.lot.collectAsState()
            // A text is over in a moment, and a few words are enough for it.
            val said = lot?.takeIf { going && (it.count == 0 || it.end == End.LATER) && it.end != null && it.end != End.CANCELLED }?.words(this)
            LaunchedEffect(said) { if (said != null) leave(said) }
            OritherTheme {
                if (said == null) key(sheet) {
                    ShareSheet(
                        lot = lot,
                        going = going,
                        files = shared.files.size,
                        link = shared.text?.let(::webLink) != null,
                        computers = targets.sorted(peers).takeIf { ready },
                        before = before,
                        chosen = HandoffTile.target(this)?.id,
                        onPick = ::send,
                        onCancel = sharing::cancel,
                        onClose = ::close,
                    )
                }
            }
        }
    }

    /** Something else is shared while this still shows. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        closing?.cancel()
        setIntent(intent)
        take(intent)
        sendTapped()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(GOING, going)
    }

    /** What [intent] brings. One without an action only wants to see what is on its way. */
    private fun take(intent: Intent) {
        shared = shared(intent, packageName)
        going = shared.isNothing
        if (shared.isNothing && intent.action != null) leave(getString(R.string.share_nothing))
        else if (shared.isNothing && sharing.lot.value == null) finishAndRemoveTask()
    }

    /** Sends to the computer that was tapped in Android's menu, if it was one. */
    private fun sendTapped() {
        val id = Targets.of(this).tapped(intent.getStringExtra(Intent.EXTRA_SHORTCUT_ID)) ?: return
        // Before the link is up, the computers of the last time still have their names.
        val computers = if (Link.ready.value) Link.peers.value else Link.before(this).orEmpty()
        computers.firstOrNull { it.id == id }?.let(::send)
    }

    private fun send(computer: Peer) {
        if (shared.isNothing) return
        opening = opening.filter(Job::isActive) + sharing.send(shared, computer)
        going = true
    }

    /** The files may still be on their way from the app that shares them. Until they are open this only goes out of sight. */
    private fun close() {
        if (opening.none(Job::isActive)) return finishAndRemoveTask()
        // Opened by that app itself it has no task of its own to go away with. Unseen it would only keep
        // touches from the app, so the sheet comes back and says what it waits for.
        if (!moveTaskToBack(false)) sheet++
        closing = lifecycleScope.launch {
            opening.joinAll()
            finishAndRemoveTask()
        }
    }

    override fun onStart() {
        super.onStart()
        sharing.watched(true)
    }

    override fun onStop() {
        super.onStop()
        sharing.watched(false)
    }

    private fun leave(words: String) {
        Toast.makeText(applicationContext, words, Toast.LENGTH_LONG).show()
        close()
    }

    companion object {
        private const val GOING = "going"

        /** Shows what is on its way now. */
        fun watch(context: Context): Intent = Intent(context, ShareActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
