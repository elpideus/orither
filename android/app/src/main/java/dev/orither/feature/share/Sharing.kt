package dev.orither.feature.share

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.os.Process
import android.os.SystemClock
import android.provider.OpenableColumns
import android.system.Os
import android.system.OsConstants
import android.util.Log
import android.widget.Toast
import androidx.annotation.StringRes
import dev.orither.R
import dev.orither.feature.Features
import dev.orither.feature.clipboard.Copied
import dev.orither.feature.clipboard.Handed
import dev.orither.feature.body
import dev.orither.feature.cancelApart
import dev.orither.feature.flag
import dev.orither.feature.notifyApart
import dev.orither.link.Link
import dev.orither.link.LinkStream
import dev.orither.link.Peer
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.sample
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

private const val CHANNEL = "sharing"
private const val NOTIFICATION = 12
private const val LATE_NOTIFICATION = 20

/** Android drops a notice's updates when they come faster than a few a second. */
private const val NOTICE_EVERY_MS = 500L

/** How long a computer has to be there again whose connection broke just now, or to say what it shares. */
private const val RETURNS_WITHIN_MS = 1_500L
private const val ASK_AGAIN_MS = 100L

/** How long what broke off rests the first time. Each time after that is twice as long, up to ten minutes. */
private const val REST_MS = 5_000L

/** How long the link takes at most, after the app has started, to reach a computer that is there. */
internal const val CONNECTS_WITHIN_MS = 10_000L

/** What stays free of the phone's storage beside files that wait. */
private const val SPARE = 1_000_000_000L

/** How a lot of files ended. */
internal enum class End {
    SENT,
    FAILED,

    /** The person did it here, and needs no word about it. */
    CANCELLED,

    /** Somebody did it at the computer. */
    CALLED_OFF,

    /** The computer is away. It goes once it is back. */
    LATER,
}

/** What comes before the first byte goes. */
internal enum class Before {
    /** The files are opened, which another app may have to fetch first. */
    OPENING,

    /** Whether the computer is there, and takes it. */
    REACHING,

    /** It is not, and what waits for it is copied. */
    KEEPING,
}

/** Files, or a text, on their way to a computer together, and how far they are. */
internal data class Lot(
    val computer: Peer,
    /** How many files. None is a text. */
    val count: Int,
    val before: Before? = null,
    /** How many the computer has said that it saved. */
    val saved: Int = 0,
    /** The file that goes now. */
    val name: String = "",
    val sent: Long = 0,
    val total: Long = 0,
    /** Null while it goes on. */
    val end: End? = null,
    /** What went wrong first, in words, when the computer said. */
    val problem: String? = null,
    /** How it ended, where there is more to say than that. */
    val said: String? = null,
    /** What it waited as until now. */
    val later: String? = null,
) {
    /** How much of it is there, from 0 to 1. */
    val part: Float get() = if (total == 0L) 0f else (sent.toFloat() / total).coerceIn(0f, 1f)
}

/**
 * Sends files, texts and links from the phone to a computer (feature `share`). It goes on when the person
 * leaves the screen it was started from, and a notice shows it then. One lot goes at a time. What is for a
 * computer that is away waits until it is back, also when the phone restarts meanwhile.
 */
internal class Sharing private constructor(private val context: Context) {
    /** [copy] is what [Waiting] calls it. */
    private class Opened(val name: String, val size: Long, val file: ParcelFileDescriptor, val copy: String = "")

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val current = MutableStateFlow<Lot?>(null)
    private val seen = MutableStateFlow(false)

    /** Whether a lot is not over yet, with all that comes after its end. Only then the next may begin. */
    private val working = MutableStateFlow(false)
    private var job: Job? = null

    /** The stream that carries a file now. Closing it is what ends a read or write that waits. */
    @Volatile private var stream: LinkStream? = null

    /** What is on its way, or how the last of it ended. */
    val lot: StateFlow<Lot?> = current

    private val done = SentLately(File(context.noBackupFilesDir, "sent"))
    private val waiting = Waiting(File(context.noBackupFilesDir, "waiting"))

    /** How often what waits broke off while its computer was there: a link can be made anew just after it began. */
    private val broken = HashMap<String, Int>()

    /** What broke off a moment ago, and is not tried again just yet. */
    private val resting = MutableStateFlow(emptySet<String>())

    /** What goes now, what waits for its computer, and what was sent last. */
    val sent: StateFlow<List<Sent>> = combine(done.all, current, waiting.all) { done, lot, waiting ->
        val going = lot?.takeIf { it.end == null && it.name.isNotEmpty() }?.let { Sent(it.name, it.computer.id, System.currentTimeMillis(), Sent.State.GOING) }
        val later = waiting.filter { it.id != lot?.later || lot.end != null }
            .flatMap { it.rows() }
        listOfNotNull(going) + later + done.filter { it.state != Sent.State.GOING }.take(SENT_KEPT - listOfNotNull(going).size)
    }.stateIn(scope, SharingStarted.Eagerly, emptyList())

    fun forgetSent() {
        done.clear()
    }

    /** What waits as [later], or of that the one file [copy], is not to be sent after all. */
    fun unsend(later: String, copy: String?) {
        scope.launch { if (copy == null) waiting.drop(later) else waiting.done(later, copy) }
    }

    /** Puts what was copied here on [computer]'s clipboard, or keeps it until that is back. What came of it, in words with the computer's name. */
    @StringRes
    fun sendCopied(copy: Copied, computer: String): Int {
        val handed = Features.clipboard.send(copy.text, computer, copy.sensitive)
        if (handed != Handed.AWAY) {
            sentText(computer, handed == Handed.SENT)
            return handed.words
        }
        // A password is not to lie in a file until then.
        if (copy.sensitive) return R.string.clip_secret_away
        scope.launch { runCatching { waiting.keepCopied(computer, copy.text, System.currentTimeMillis()) }.onFailure { sentText(computer, went = false) } }
        return R.string.share_later
    }

    /** Text went to [computer]'s clipboard, or could not. */
    private fun sentText(computer: String, went: Boolean) {
        keep(null, computer, if (went) Sent.State.SENT else Sent.State.FAILED)
        if (went) Targets.of(context).used(computer)
    }

    private fun keep(name: String?, computer: String, state: Sent.State, link: Boolean = false) =
        done.settle(Sent(name, computer, System.currentTimeMillis(), state, link))

    init {
        @OptIn(FlowPreview::class)
        scope.launch { combine(current, seen, ::Pair).sample(NOTICE_EVERY_MS).collect { (lot, seen) -> tell(lot.takeUnless { seen }) } }
        scope.launch {
            waiting.load()
            combine(Link.ready, Link.peers, waiting.all, working, resting) { ready, computers, _, _, _ -> computers.takeIf { ready } }.collect { it?.let(::sendWaiting) }
        }
    }

    /**
     * Sends [shared] to [computer], or keeps it until that is back. Behind another lot it waits for its turn.
     * Another app's leave to read the files ends with the screen that got it, so that has to stay until what
     * this returns is over: then they are open, or not wanted any more.
     */
    @Synchronized
    fun send(shared: Shared, computer: Peer): Job {
        val files = scope.async { open(shared.files) }
        val asked = Lot(computer, shared.files.size, if (shared.text == null) Before.OPENING else Before.REACHING)
        if (working.value) {
            toast(R.string.share_after, computer)
            scope.launch {
                val open = files.await()
                val lot = asked.copy(total = open.sumOf { it.size })
                runCatching { keepFor(lot, shared.text, open) {} }.onFailure {
                    failed(lot, shared.text, open)
                    val why = if (hasRoom(lot)) R.string.share_failed else R.string.share_no_room
                    withContext(Dispatchers.Main) { toast(why, computer) }
                }
            }.invokeOnCompletion { files.close() }
            return files
        }
        begin(asked, files) {
            val open = files.await()
            val lot = asked.copy(before = Before.REACHING, total = open.sumOf { it.size })
            current.value = lot
            when {
                !reach(computer.id) -> later(lot, shared.text, open)
                shared.text != null -> if (!sendText(shared.text, computer)) later(lot, shared.text, open)
                else -> deliver(open, shared.files.size, computer)
            }
        }
        return files
    }

    private fun toast(@StringRes words: Int, computer: Peer) =
        Toast.makeText(context, context.getString(words, computer.device.name), Toast.LENGTH_LONG).show()

    private fun begin(lot: Lot, files: Deferred<List<Opened>>, work: suspend () -> Unit) {
        working.value = true
        current.value = lot
        job = scope.launch {
            try {
                work()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                Log.w("Orither", "sending ended: ${failure.javaClass.simpleName}")
            }
        }.apply {
            // Also when it was cancelled before it began.
            invokeOnCompletion { cancelled ->
                files.close()
                current.update { if (it?.end == null) it?.copy(end = if (cancelled == null) End.FAILED else End.CANCELLED) else it }
                working.value = false
            }
        }
    }

    private fun end(end: End, said: String? = null) = current.update { it?.copy(end = end, said = said) }

    private fun List<Opened>.close() = forEach { runCatching { it.file.close() } }

    /** Closes them once they are open, and opens no more. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun Deferred<List<Opened>>.close() {
        cancel()
        invokeOnCompletion { ended -> if (ended == null) getCompleted().close() }
    }

    private fun isThere(computer: String) = Link.peers.value.any { it.id == computer && it.online }

    /** Whether [computer] is there. The link takes a moment to come up after the app has started, or the network has changed. */
    private suspend fun reach(computer: String): Boolean {
        val starting = Process.getStartElapsedRealtime() + CONNECTS_WITHIN_MS - SystemClock.elapsedRealtime()
        return withTimeoutOrNull(maxOf(starting, RETURNS_WITHIN_MS)) { Link.peers.first { isThere(computer) } } != null
    }

    /** A link opens on the computer unless it was [copied], and any other text goes to its clipboard. False if the computer went away meanwhile. */
    private suspend fun sendText(text: String, computer: Peer, copied: Boolean = false): Boolean {
        val (id, name) = computer.id to computer.device.name
        val link = webLink(text).takeUnless { copied }
        // One that finds nothing to open it with gets the link as text.
        if (link != null && runCatching { Link.call(id, ID, "link", body(mapOf("url" to link))).flag("opened") }.getOrDefault(false)) {
            keep(null, id, Sent.State.ARRIVED, link = true)
            Targets.of(context).used(id)
            end(End.SENT, context.getString(R.string.share_link_opened, name))
            return true
        }
        var handed = Features.clipboard.send(text, id)
        // It says whether it shares its clipboard just after it has connected.
        withTimeoutOrNull(RETURNS_WITHIN_MS) {
            while (handed == Handed.UNSHARED || handed == Handed.AWAY) {
                delay(ASK_AGAIN_MS)
                handed = Features.clipboard.send(text, id)
            }
        }
        if (handed == Handed.AWAY) return false
        val sent = handed == Handed.SENT
        sentText(id, sent)
        end(if (sent) End.SENT else End.FAILED, context.getString(handed.words, name))
        return true
    }

    /** Keeps what [lot] is until its computer is back. */
    private suspend fun later(lot: Lot, text: String?, files: List<Opened>) {
        current.update { it?.copy(before = Before.KEEPING, sent = 0, total = lot.total) }
        val job = currentCoroutineContext()
        try {
            keepFor(lot, text, files) { copied ->
                job.ensureActive()
                current.update { it?.copy(sent = it.sent + copied) }
            }
            end(End.LATER)
        } catch (failure: CancellationException) {
            throw failure
        } catch (_: Exception) {
            failed(lot, text, files)
            end(End.FAILED, context.getString(R.string.share_no_room, lot.computer.device.name).takeUnless { hasRoom(lot) })
        }
    }

    private fun keepFor(lot: Lot, text: String?, files: List<Opened>, onCopied: (Int) -> Unit) {
        val now = System.currentTimeMillis()
        if (text != null) return waiting.keep(lot.computer.id, text, now)
        check(files.isNotEmpty() && hasRoom(lot))
        waiting.keep(lot.computer.id, files.map { it.name to ParcelFileDescriptor.AutoCloseInputStream(it.file) }, now, onCopied)
    }

    private fun hasRoom(lot: Lot) = lot.total + SPARE < context.noBackupFilesDir.usableSpace

    private fun failed(lot: Lot, text: String?, files: List<Opened>) =
        (if (text != null) listOf(null) else files.map { it.name }).forEach { keep(it, lot.computer.id, Sent.State.FAILED) }

    /** Sends the oldest that waits for one of [computers] that is there now, and gives up what has waited too long. */
    @Synchronized
    private fun sendWaiting(computers: List<Peer>) {
        val there = computers.filter { it.online }.associateBy { it.id }
        val away = waiting.all.value.filter { it.computer !in there }.mapTo(HashSet()) { it.id }
        broken -= away
        resting.update { it - away }
        val now = System.currentTimeMillis()
        waiting.all.value.filter { all -> computers.none { it.id == all.computer } }.forEach { waiting.drop(it.id) }
        waiting.all.value.filter { it.isOver(now) && it.computer !in there }.forEach { late ->
            waiting.drop(late.id)
            late.files.values.ifEmpty { listOf(null) }.forEach { keep(it, late.computer, Sent.State.FAILED) }
            val name = computers.first { it.id == late.computer }.device.name
            notice(LATE_NOTIFICATION, context.getString(R.string.share_too_late, name), null)
        }
        if (working.value) return
        val next = waiting.all.value.firstOrNull { it.computer in there && it.id !in resting.value } ?: return
        val computer = there.getValue(next.computer)
        val files = next.files.mapNotNull { (copy, name) ->
            runCatching { ParcelFileDescriptor.open(waiting.file(next, copy), ParcelFileDescriptor.MODE_READ_ONLY) }.getOrNull()?.let { Opened(name, it.statSize, it, copy) }
        }
        begin(Lot(computer, next.files.size, Before.REACHING, total = files.sumOf { it.size }, later = next.id), CompletableDeferred(files)) {
            if (next.text == null) deliver(files, next.files.size, computer, next)
            else if (sendText(next.text, computer, next.copied)) waiting.drop(next.id)
            else waitOn(next)
        }
    }

    /** [later] broke off, and goes on waiting. */
    @Synchronized
    private fun waitOn(later: Later) {
        val times = broken.merge(later.id, 1, Int::plus) ?: 1
        resting.update { it + later.id }
        current.value = null
        scope.launch {
            delay(REST_MS shl minOf(times - 1, 7))
            resting.update { it - later.id }
        }
    }

    fun cancel() {
        job?.cancel()
        stream?.close()
    }

    /** A screen shows [lot], so that no notice has to, not even afterwards when it showed how that ended. */
    fun watched(on: Boolean) {
        if (!on) current.update { if (it?.end == null) it else null }
        seen.value = on
    }

    /** Sends [files] one after the other. Of what waited as [later] they are the copies, and what does not go now waits on. */
    private suspend fun deliver(files: List<Opened>, count: Int, computer: Peer, later: Later? = null) {
        val batch = UUID.randomUUID().toString()
        var problem: String? = null
        val left = ArrayDeque(files)
        fun settle(state: Sent.State) = left.removeFirst().let { file ->
            keep(file.name, computer.id, state)
            if (later != null) waiting.done(later.id, file.copy)
        }
        try {
            // What waited is not lost when the app ends: it goes the next time.
            if (later == null) done.begin(files.map { Sent(it.name, computer.id, System.currentTimeMillis(), Sent.State.GOING) })
            for ((index, file) in files.withIndex()) {
                current.update { it?.copy(name = file.name, before = null) }
                try {
                    deliver(file, Parcel(file.name, file.size, batch, index, count), computer)
                    current.update { it?.copy(saved = it.saved + 1) }
                    settle(Sent.State.ARRIVED)
                } catch (refused: Refused) {
                    // This one, not the connection: the next may still fit.
                    problem = problem ?: refused.message
                    settle(Sent.State.FAILED)
                }
            }
            current.update { it?.copy(end = if (it.saved == count) End.SENT else End.FAILED, problem = problem) }
            Targets.of(context).used(computer.id)
        } catch (failure: Exception) {
            // Cancelling closes the stream, so it can show as either.
            val cancelled = !currentCoroutineContext().isActive
            val end = if (cancelled) End.CANCELLED else if (failure is CalledOff) End.CALLED_OFF else End.FAILED
            // Not its message, which can name the file.
            if (end == End.FAILED) Log.i("Orither", "sending broke off: ${failure.javaClass.simpleName}")
            if (later != null && end == End.FAILED) return waitOn(later)
            // The connection, and not the files: what is left goes once it is back.
            if (end == End.FAILED) return keepRest(left.toList(), computer)
            current.update { it?.copy(end = end, problem = problem) }
            if (cancelled) done.takeBack() else while (left.isNotEmpty()) settle(if (end == End.CALLED_OFF) Sent.State.CANCELLED else Sent.State.FAILED)
            if (later != null) waiting.drop(later.id)
            if (failure is CancellationException) throw failure
        }
    }

    private suspend fun keepRest(files: List<Opened>, computer: Peer) {
        done.takeBack()
        // One of them was read in part.
        files.forEach { runCatching { Os.lseek(it.file.fileDescriptor, 0, OsConstants.SEEK_SET) } }
        later(Lot(computer, files.size, total = files.sumOf { it.size }), null, files)
    }

    private suspend fun deliver(file: Opened, parcel: Parcel, computer: Peer) {
        // Not to be left halfway: nobody would close a stream that opened after all.
        val stream = withContext(NonCancellable) { Link.open(computer.id, ID, "file", body(parcel)) }
        this.stream = stream
        try {
            // Cancelled while the stream opened, when there was nothing to close yet.
            currentCoroutineContext().ensureActive()
            stream.socket().use { socket ->
                val input = ParcelFileDescriptor.AutoCloseInputStream(file.file.dup())
                val out = FileOutputStream(socket.fileDescriptor)
                val answer = FileInputStream(socket.fileDescriptor)
                input.use {
                    deliver(it, parcel.size, out, { Os.shutdown(socket.fileDescriptor, OsConstants.SHUT_WR) }, answer) { bytes ->
                        current.update { lot -> lot?.copy(sent = lot.sent + bytes) }
                    }
                }
            }
        } finally {
            this.stream = null
            stream.close()
        }
    }

    /** Opens [files] one after the other, for as long as somebody wants them. */
    private suspend fun open(files: List<Uri>): List<Opened> {
        val open = ArrayList<Opened>()
        try {
            for (file in files) {
                open(file)?.let(open::add)
                currentCoroutineContext().ensureActive()
            }
            return open
        } catch (cancelled: CancellationException) {
            open.close()
            throw cancelled
        }
    }

    /** Null when the file cannot be read, which then counts as not sent. */
    private suspend fun open(uri: Uri): Opened? = runCatching {
        val resolver = context.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
            ?: uri.lastPathSegment ?: context.getString(R.string.share_unnamed)
        val file = checkNotNull(resolver.openFileDescriptor(uri, "r"))
        if (file.statSize >= 0) Opened(name, file.statSize, file) else copied(name, file)
    }.getOrNull()

    /** Some apps make a file up as it is read, and its length shows only at its end. */
    private suspend fun copied(name: String, file: ParcelFileDescriptor): Opened {
        val job = currentCoroutineContext()
        val copy = File.createTempFile("share", null, context.cacheDir)
        try {
            ParcelFileDescriptor.AutoCloseInputStream(file).use { input -> copy.outputStream().use { input.copy(it) { job.ensureActive() } } }
            val whole = ParcelFileDescriptor.open(copy, ParcelFileDescriptor.MODE_READ_ONLY)
            return Opened(name, whole.statSize, whole)
        } finally {
            // What is open stays readable without its name.
            copy.delete()
        }
    }

    private fun tell(lot: Lot?) {
        if (lot == null || lot.end == End.CANCELLED) return context.getSystemService(NotificationManager::class.java).cancelApart(NOTIFICATION)
        notice(NOTIFICATION, lot.words(context), if (lot.end == null) lot.name else lot.about(context), lot.takeIf { it.end == null })
    }

    /** Shows how far [going] is, or without one, words about what is over. */
    private fun notice(id: Int, title: String, about: String?, going: Lot? = null) {
        val notifications = context.getSystemService(NotificationManager::class.java)
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.share_channel), NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(context, 0, ShareActivity.watch(context), PendingIntent.FLAG_IMMUTABLE)
        val notice = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(about)
            .setContentIntent(open)
            .setOnlyAlertOnce(true)
        if (going != null) {
            val stop = PendingIntent.getBroadcast(context, 0, Intent(context, StopSharing::class.java), PendingIntent.FLAG_IMMUTABLE)
            notice.setOngoing(true)
                .setProgress(100, (going.part * 100).toInt(), going.part == 0f)
                .addAction(Notification.Action.Builder(null, context.getString(R.string.cancel), stop).build())
        } else {
            notice.setAutoCancel(true)
        }
        notifications.notifyApart(id, notice)
    }

    companion object {
        /** The computer's feature that takes them. */
        const val ID = "share"

        @Volatile private var only: Sharing? = null

        fun of(context: Context): Sharing =
            only ?: synchronized(this) { only ?: Sharing(context.applicationContext).also { only = it } }
    }
}

/** Where [this] stands, in one line. */
internal fun Lot.words(context: Context): String {
    val files = context.resources.getQuantityString(R.plurals.share_files, count, count)
    return said ?: when {
        end == null && before == Before.OPENING -> context.getString(R.string.share_opening, files)
        end == null && before == Before.REACHING -> context.getString(R.string.share_reaching, computer.device.name)
        end == null && before == Before.KEEPING -> context.getString(R.string.share_keeping, computer.device.name)
        end == End.LATER -> context.getString(R.string.share_later, computer.device.name)
        end == null -> context.getString(R.string.share_sending, files, computer.device.name)
        end == End.SENT -> context.getString(R.string.share_sent, files, computer.device.name)
        end == End.CANCELLED -> context.getString(R.string.share_cancelled)
        end == End.CALLED_OFF -> context.getString(R.string.share_called_off, computer.device.name)
        else -> arrived(context)
    }
}

/** What there is to say besides, once it has ended. */
internal fun Lot.about(context: Context): String? = if (end == End.CALLED_OFF) arrived(context) else problem

private fun Lot.arrived(context: Context) = if (saved > 0) context.getString(R.string.share_some, saved, count) else context.getString(R.string.share_failed)

/** "Cancel" on the notice of files that are on their way. */
class StopSharing : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = Sharing.of(context).cancel()
}
