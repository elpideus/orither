package dev.orither.ui

import android.content.Context
import android.net.Uri
import android.text.format.DateUtils
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExitTransition
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.orither.R
import dev.orither.feature.share.Sent
import dev.orither.link.Peer

/** The ways to send something to one computer. */
internal class Sending(val files: () -> Unit, val photos: () -> Unit, val clipboard: () -> Unit)

@Composable
internal fun rememberSending(computer: Peer): Sending {
    val backend = LocalBackend.current
    val context = LocalContext.current
    // The one that was tapped. While the person chooses, the page can come to be about another computer.
    var to by rememberSaveable { mutableStateOf<String?>(null) }
    val chosen = { files: List<Uri> -> to?.takeIf { files.isNotEmpty() }?.let { backend.send(context, files, it) } ?: Unit }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments(), chosen)
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(), chosen)
    return Sending(
        files = {
            to = computer.id
            files.launch(arrayOf("*/*"))
        },
        photos = {
            to = computer.id
            photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
        },
        clipboard = {
            Toast.makeText(context, context.getString(backend.sendClipboard(computer.id), computer.device.name), Toast.LENGTH_LONG).show()
        },
    )
}

/** Says of the buttons above it that they work although [computer] is away. */
@Composable
internal fun GoesLater(computer: Peer) {
    AnimatedVisibility(!computer.online && !connecting(), enter = Coming, exit = ExitTransition.None) {
        Text(
            stringResource(R.string.send_away),
            Modifier.padding(start = 16.dp, top = 12.dp, end = 16.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

/** What the phone can send to the computer in use, also while that is away, and what it sent last. */
@Composable
internal fun SendPage() {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val computers by backend.computers.collectAsState()
    val sent by backend.sent.collectAsState()
    val computer = computers.inUse(memory.picked, connecting()) ?: return
    val send = rememberSending(computer)
    TabPage(stringResource(R.string.tab_send)) {
        section {
            Column {
                Heading(stringResource(R.string.send_to, computer.device.name))
                val takesFiles = Tool.FILES in offersOf(computer)
                Tiles(3) { index ->
                    when (index) {
                        0 -> Tile(stringResource(R.string.send_files), R.drawable.ic_file, enabled = takesFiles, tall = true, onClick = send.files)
                        1 -> Tile(stringResource(R.string.send_photos), R.drawable.ic_image, enabled = takesFiles, tall = true, onClick = send.photos)
                        else -> Tile(stringResource(R.string.send_clipboard), R.drawable.ic_clipboard, tall = true, onClick = send.clipboard)
                    }
                }
                GoesLater(computer)
            }
        }
        if (sent.isNotEmpty()) section(beside = true) { SentLately(sent, computers) }
    }
}

/** "Today, 12:04", and only the day for what is older. */
private fun dayAndTime(context: Context, at: Long): String {
    val day = DateUtils.getRelativeTimeSpanString(at, System.currentTimeMillis(), DateUtils.DAY_IN_MILLIS, DateUtils.FORMAT_ABBREV_MONTH or DateUtils.FORMAT_SHOW_DATE)
    if (!DateUtils.isToday(at)) return day.toString()
    return context.getString(R.string.sent_at, day, DateUtils.formatDateTime(context, at, DateUtils.FORMAT_SHOW_TIME))
}

@DrawableRes
private fun kindOf(name: String?): Int {
    if (name == null) return R.drawable.ic_clipboard
    val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.').lowercase()).orEmpty()
    return if (type.startsWith("image/") || type.startsWith("video/")) R.drawable.ic_image else R.drawable.ic_file
}

@Composable
private fun SentLately(sent: List<Sent>, computers: List<Peer>) {
    val backend = LocalBackend.current
    if (sent.isEmpty()) return
    val scheme = MaterialTheme.colorScheme
    Column {
        Group(stringResource(R.string.sent_title)) {
            sent.forEachIndexed { index, one ->
                // As many come after it, whatever comes before.
                row(sent.size - index) {
                    val time = dayAndTime(LocalContext.current, one.at)
                    val name = one.name ?: stringResource(if (one.link) R.string.sent_link else R.string.sent_text)
                    NavRow(
                        name,
                        about = when (one.state) {
                            Sent.State.WAITING -> stringResource(R.string.sent_waiting, computers.firstOrNull { it.id == one.computer }?.device?.name.orEmpty())
                            Sent.State.FAILED -> stringResource(R.string.sent_failed, time)
                            Sent.State.CANCELLED -> stringResource(R.string.sent_cancelled, time)
                            else -> time
                        },
                        icon = if (one.name == null && one.link) R.drawable.ic_globe else kindOf(one.name),
                        trailing = {
                            when (one.state) {
                                Sent.State.WAITING -> {
                                    val label = stringResource(R.string.sent_unsend, name)
                                    IconButton({ one.later?.let { backend.unsend(it, one.copy) } }) { Glyph(R.drawable.ic_close, tint = scheme.onSurfaceVariant, label = label) }
                                }
                                Sent.State.GOING -> Glyph(R.drawable.ic_send, tint = scheme.onSurfaceVariant, label = stringResource(R.string.sent_going))
                                Sent.State.ARRIVED -> Glyph(R.drawable.ic_check, tint = scheme.onSurfaceVariant, label = stringResource(R.string.sent_arrived))
                                Sent.State.SENT -> Glyph(R.drawable.ic_check, tint = scheme.onSurfaceVariant, label = stringResource(R.string.sent_gone))
                                Sent.State.FAILED -> Glyph(R.drawable.ic_warning, tint = scheme.error)
                                Sent.State.CANCELLED -> Glyph(R.drawable.ic_close, tint = scheme.onSurfaceVariant)
                            }
                        },
                        onClick = null,
                    )
                }
            }
        }
        // What still waits is not sent yet, and stays.
        if (sent.any { it.state != Sent.State.WAITING }) PlainButton(stringResource(R.string.sent_clear), onClick = backend::forgetSent)
    }
}
