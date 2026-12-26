package dev.orither.feature.share

import android.util.AtomicFile
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Something this phone sent to a computer: a file by its [name], or a text or a link when that is null. */
@Serializable
internal data class Sent(
    val name: String?,
    val computer: String,
    val at: Long,
    val state: State,
    /** Whether the text is a link. */
    val link: Boolean = false,
    /** What it waits as, by which it can be taken back. */
    val later: String? = null,
    /** Which of the files that wait together, if it is one. */
    val copy: String? = null,
) {
    enum class State {
        /** It goes once the computer is back. [Waiting] keeps it, and not this list. */
        WAITING,
        GOING,

        /** The computer said that it has it. */
        ARRIVED,

        /** It went out while the two were connected. Nobody confirms text. */
        SENT,
        FAILED,

        /** Somebody cancelled at the computer. */
        CANCELLED,
    }
}

/** How many are kept. */
internal const val SENT_KEPT = 10

private val Sent.goes get() = state == Sent.State.GOING

/** Files on their way are kept besides, however many. */
private fun List<Sent>.trimmed() = filter { it.goes } + filterNot { it.goes }.take(SENT_KEPT)

internal fun List<Sent>.with(sent: Sent) = (listOf(sent) + this).trimmed()

/** What became of a file on its way: [sent] takes its place. */
internal fun List<Sent>.settled(sent: Sent): List<Sent> {
    val before = firstOrNull { it.goes && it.name == sent.name && it.computer == sent.computer }
    return (if (before == null) this else this - before).with(sent)
}

/** Nothing goes on after the app has ended, so what was on its way then did not arrive. */
internal fun List<Sent>.afterRestart() = map { if (it.goes) it.copy(state = Sent.State.FAILED) else it }.trimmed()
internal fun List<Sent>.written() = Json.encodeToString(this)
internal fun sentIn(text: String): List<Sent> = runCatching { Json.decodeFromString<List<Sent>>(text) }.getOrDefault(emptyList())

/**
 * The last things sent from this phone, the newest first. What files are called is nobody else's
 * business: the names are in [file] alone, which has to be one that Android never backs up, and in no log.
 */
internal class SentLately(private val file: File) {
    /** One thing after the other, so that nothing is added before the list is read. */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))

    private val current = MutableStateFlow(emptyList<Sent>())

    /** Also what is on its way, or waits for its turn. */
    val all: StateFlow<List<Sent>> = current

    init {
        scope.launch {
            val before = sentIn(runCatching { AtomicFile(file).readFully().decodeToString() }.getOrDefault(""))
            current.value = before.afterRestart()
            if (current.value != before) write()
        }
    }

    /** They stand on the disk before the first of them goes, so that none is lost without a word when the app ends. */
    suspend fun begin(files: List<Sent>) = change { files + it }.join()

    /** [sent] is new, or was on its way until now. */
    fun settle(sent: Sent) = change { it.settled(sent) }

    /** The person took back what had not gone yet. */
    fun takeBack() = change { all -> all.filterNot { it.goes } }

    fun clear() = change { all -> all.filter { it.goes } }

    private fun change(to: (List<Sent>) -> List<Sent>) = scope.launch {
        current.value = to(current.value)
        write()
    }

    private fun write() {
        val kept = AtomicFile(file)
        // Without room for it the list is only shorter the next time.
        val out = runCatching { kept.startWrite() }.getOrNull() ?: return
        runCatching { out.write(current.value.written().toByteArray()) }
            .onSuccess { kept.finishWrite(out) }
            .onFailure { kept.failWrite(out) }
    }
}
