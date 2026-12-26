package dev.orither.feature.share

import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

private const val DAY_MS = 24 * 60 * 60_000L

/** How long files wait for a computer, and text, which is seldom of use for longer. */
private const val FILES_WAIT_MS = 7 * DAY_MS
private const val TEXT_WAITS_MS = DAY_MS

/** What says what is in a folder. A folder without it was not finished. */
private const val LIST = "list"

/** What waits for a [computer] that is away: copies of files, by their names, or [text]. */
@Serializable
internal data class Later(
    val id: String,
    val computer: String,
    val at: Long,
    /** The file's own name, by the name of its copy. */
    val files: Map<String, String> = emptyMap(),
    val text: String? = null,
    /** The text was copied here and is for the clipboard there, also where it is a link. */
    val copied: Boolean = false,
) {
    fun isOver(now: Long) = now - at > if (text == null) FILES_WAIT_MS else TEXT_WAITS_MS

    /** As the list shows it: each file by itself, as each can be taken back. */
    fun rows(): List<Sent> {
        if (text != null) return listOf(Sent(null, computer, at, Sent.State.WAITING, !copied && webLink(text) != null, id))
        return files.map { (copy, name) -> Sent(name, computer, at, Sent.State.WAITING, later = id, copy = copy) }
    }
}

/**
 * Keeps in [folder] what waits for a computer. Android must never back that folder up. Copies, as another app's
 * leave to read its files ends soon, and each lot in a folder of its own that goes once it is sent.
 */
internal class Waiting(private val folder: File) {
    private val current = MutableStateFlow(emptyList<Later>())

    /** The oldest first. */
    val all: StateFlow<List<Later>> = current

    /** Reads what waited as the app ended. */
    @Synchronized
    fun load() {
        current.value = folder.listFiles().orEmpty().mapNotNull { lot ->
            runCatching { Json.decodeFromString<Later>(lot.resolve(LIST).readText()) }
                .onFailure { lot.deleteRecursively() }
                .getOrNull()
        }.sortedBy { it.at }
    }

    fun keep(computer: String, text: String, now: Long) = add(Later(UUID.randomUUID().toString(), computer, now, text = text))

    /** Keeps what was copied for [computer]'s clipboard, which holds one thing: what waited for it before is over. */
    @Synchronized
    fun keepCopied(computer: String, text: String, now: Long) {
        val before = current.value.filter { it.copied && it.computer == computer }
        add(Later(UUID.randomUUID().toString(), computer, now, text = text, copied = true))
        before.forEach { drop(it.id) }
    }

    /** Copies [files], each with its name, and says with [onCopied] how many bytes more are there. Throws where one cannot be copied. */
    fun keep(computer: String, files: List<Pair<String, InputStream>>, now: Long, onCopied: (Int) -> Unit) {
        val id = UUID.randomUUID().toString()
        val lot = folder.resolve(id)
        try {
            check(lot.mkdirs())
            val names = files.mapIndexed { index, (name, input) ->
                lot.resolve("$index").outputStream().use { output -> input.copy(output, onCopied) }
                "$index" to name
            }
            add(Later(id, computer, now, names.toMap()))
        } catch (failure: Throwable) {
            lot.deleteRecursively()
            throw failure
        }
    }

    fun file(later: Later, copy: String): File = folder.resolve(later.id).resolve(copy)

    /** One of the files is done with, and so is the lot after its last. */
    @Synchronized
    fun done(id: String, copy: String) {
        val later = current.value.firstOrNull { it.id == id } ?: return
        val left = later.copy(files = later.files - copy)
        if (left.files.isEmpty()) return drop(id)
        write(left)
        file(left, copy).delete()
        current.update { all -> all.map { if (it.id == id) left else it } }
    }

    @Synchronized
    fun drop(id: String) {
        folder.resolve(id).deleteRecursively()
        current.update { all -> all.filterNot { it.id == id } }
    }

    @Synchronized
    private fun add(later: Later) {
        write(later)
        current.update { it + later }
    }

    /** Whole or not at all, also when the phone goes off in the middle. */
    private fun write(later: Later) {
        val lot = folder.resolve(later.id).also(File::mkdirs)
        val new = lot.resolve("$LIST.new")
        new.outputStream().use {
            it.write(Json.encodeToString(later).toByteArray())
            it.fd.sync()
        }
        check(new.renameTo(lot.resolve(LIST)))
    }
}

internal fun InputStream.copy(to: OutputStream, onCopied: (Int) -> Unit) {
    val piece = ByteArray(64 * 1024)
    while (true) {
        val read = read(piece)
        if (read < 0) return
        to.write(piece, 0, read)
        onCopied(read)
    }
}
