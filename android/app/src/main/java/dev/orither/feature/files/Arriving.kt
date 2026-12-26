package dev.orither.feature.files

import android.system.Os
import android.system.OsConstants
import android.util.Log
import dev.orither.feature.text
import dev.orither.link.LinkStream
import java.io.DataInputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.file.Files as Disk
import java.nio.file.LinkOption
import java.nio.file.NoSuchFileException
import java.nio.file.attribute.BasicFileAttributes
import java.util.UUID
import kotlin.io.path.readAttributes
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

private const val PIECE = 64 * 1024
private const val HALF = ".orither-"

/** Every file system of a phone takes a name of this many bytes. */
private const val LONG_NAME = 255

/** Why a file from the computer was not saved. The computer gets [id] and [words], which it puts after the file's name. */
internal enum class Why(val words: String) {
    NAME_TOO_LONG("Its name is too long for your phone"),
    NO_NAME("That is not a file's name"),
    NO_ROOM("There is not enough room on your phone"),
    NO_FOLDER("That folder is not on your phone any more"),
    NOT_THERE("That place is outside the phone's storage"),

    /** The person did it, on the phone. */
    CANCELLED("Cancelled on your phone"),

    /** It ended before all of it was here, as when somebody stops it at the computer. */
    CUT("The file did not come to its end"),

    /** The same, because the connection is gone. */
    BROKE_OFF("The connection broke off"),
    FAILED("Your phone could not save it"),
    ;

    val id: String get() = name.lowercase()
}

internal class Unsaved(val why: Why) : IOException(why.words)

/** What went wrong, whoever noticed it. */
internal fun whyOf(failure: Exception): Why = (failure as? Unsaved)?.why ?: Why.FAILED

/** What to do with a file whose name is taken. */
internal enum class Taken {
    /** It becomes "name (1)", or the next number that is free. */
    NUMBER,

    /** The same, but one with the very same content is not saved twice. */
    REUSE,

    /** It takes the old one's place, once it is whole. */
    REPLACE,
}

/** One at a time looks for a free name and takes it. */
private val naming = Any()

/** The part files of now, written down where they outlast the app: it may be ended before it can take them away. */
internal interface Halves {
    fun add(half: File)

    fun remove(half: File)
}

/**
 * A file on its way into [folder]. It grows in a hidden file beside its place, so what is there
 * under its name stays whole until all of the new one has come, and nothing is left of one that has not.
 */
internal class Arriving(
    private val folder: File,
    name: String,
    private val taken: Taken,
    private val halves: Halves,
) : AutoCloseable {
    private val name = File(name).name
    val half: File = folder.resolve("$HALF${UUID.randomUUID()}")

    init {
        if (this.name in listOf("", ".", "..")) throw Unsaved(Why.NO_NAME)
        // Before all of it has come for nothing.
        if (isTooLong(folder.resolve(this.name))) throw Unsaved(Why.NAME_TOO_LONG)
        halves.add(half)
    }

    /** Puts the whole file in its place, and says where that is. */
    fun keep(): File {
        synchronized(naming) {
            val names = numbered(folder, name)
            if (taken == Taken.REUSE) names.takeWhile(File::exists).find { isSame(it, half) }?.let { return it }
            val target = if (taken == Taken.REPLACE) names.first() else names.first { !it.exists() }
            if (!half.renameTo(target)) throw Unsaved(if (isTooLong(target)) Why.NAME_TOO_LONG else Why.FAILED)
            return target
        }
    }

    /** After [keep] there is nothing left to take away. */
    override fun close() {
        half.delete()
        halves.remove(half)
    }
}

/**
 * Whether the folder takes no name this long. That is 255 bytes in the phone's own storage and 255
 * letters on most cards, so only the folder itself knows.
 */
private fun isTooLong(file: File): Boolean = file.name.toByteArray().size > LONG_NAME && try {
    file.toPath().readAttributes<BasicFileAttributes>(LinkOption.NOFOLLOW_LINKS)
    false
} catch (_: NoSuchFileException) {
    false
} catch (_: IOException) {
    true
}

private fun isSame(one: File, other: File): Boolean = try {
    hasContentOf(one, other)
} catch (_: IOException) {
    // Android keeps one from before Orither was installed anew to itself.
    false
}

private fun hasContentOf(one: File, other: File): Boolean {
    if (!one.isFile || one.length() != other.length()) return false
    DataInputStream(one.inputStream()).use { a ->
        DataInputStream(other.inputStream()).use { b ->
            val (x, y) = ByteArray(PIECE) to ByteArray(PIECE)
            var left = one.length()
            while (left > 0) {
                val now = minOf(left, PIECE.toLong()).toInt()
                a.readFully(x, 0, now)
                b.readFully(y, 0, now)
                if (!x.contentEquals(y)) return false
                left -= now
            }
        }
    }
    return true
}

/** [name] in [folder], then "name (1)" and so on. */
private fun numbered(folder: File, name: String): Sequence<File> {
    // "archive (1).zip", but ".profile (1)": a dot at the start is no ending.
    val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
    return generateSequence(0) { it + 1 }.map { folder.resolve(if (it == 0) name else "${name.take(dot)} ($it)${name.drop(dot)}") }
}

/** The place [name] has in [folder], which has to be a name and lead nowhere else. */
internal fun within(folder: File, name: String): File {
    if (name in listOf("", ".", "..") || '/' in name) throw Unsaved(Why.NO_NAME)
    if (!folder.isDirectory) throw Unsaved(Why.NO_FOLDER)
    return folder.resolve(name).also { if (isTooLong(it)) throw Unsaved(Why.NAME_TOO_LONG) }
}

/** Moves a file or a folder to [folder] and calls it [name], or the next name like it that is free, and says where it is. */
internal fun moved(from: File, folder: File, name: String): File {
    val wanted = within(folder, name)
    check(!folder.startsWith(from)) { "A folder cannot go into itself" }
    if (wanted == from) return from
    synchronized(naming) {
        // Where large and small letters are the same, the name in other letters is still the same file's.
        val target = if (wanted.exists() && Disk.isSameFile(wanted.toPath(), from.toPath())) wanted else numbered(folder, name).first { !it.exists() }
        check(from.renameTo(target)) { "Your phone could not move ${from.name} there" }
        return target
    }
}

/**
 * Saves the file that the computer sends on this stream, and returns where, or null if it could not.
 * [body] has its `name` and its `size`, and the computer waits to hear what came of it. [arrival]
 * shows it on the phone, where the person can cancel it.
 */
internal suspend fun LinkStream.saveFile(body: JsonElement, taken: Taken, halves: Halves, arrival: Arrival, folder: () -> File): File? {
    val name = body.text("name")
    val size = body.text("size").toLong()
    val failed: (Exception) -> Unit = {
        Log.w("Orither", "a file from the computer was not saved: ${it.message}")
        arrival.failed(whyOf(it))
    }
    return socket().use { socket ->
        // Its end is what a read that waits for the computer notices.
        arrival.onCancel { runCatching { Os.shutdown(socket.fileDescriptor, OsConstants.SHUT_RD) } }
        answer(FileOutputStream(socket.fileDescriptor), failed) {
            save(FileInputStream(socket.fileDescriptor), size, folder(), name, taken, halves, arrival::got).also(arrival::saved)
        }
    }
}

/** Saves the [size] bytes that come [from] the computer in [folder], all of them or nothing, and says where. [got] hears of each piece. */
internal fun save(from: InputStream, size: Long, folder: File, name: String, taken: Taken, halves: Halves, got: (Int) -> Unit = {}): File {
    if (!folder.isDirectory) throw Unsaved(Why.NO_FOLDER)
    if (folder.usableSpace < size) throw Unsaved(Why.NO_ROOM)
    return Arriving(folder, name, taken, halves).use { arriving ->
        arriving.half.outputStream().use { copyAll(from, it, size, got) }
        arriving.keep()
    }
}

/**
 * Has [save] save a file, and tells the computer: "saved" with the name the file got, or "error" with
 * why there is none, in words and as "why", an id of [Why]. "cancelled" is for the whole lot.
 */
internal fun answer(computer: OutputStream, failed: (Exception) -> Unit = {}, save: () -> File): File? {
    var saved: File? = null
    val answer = try {
        saved = save()
        buildJsonObject { put("saved", saved.name) }
    } catch (failure: Exception) {
        failed(failure)
        val why = whyOf(failure)
        buildJsonObject {
            put("error", why.words)
            put("why", why.id)
            if (why == Why.CANCELLED) put("cancelled", true)
        }
    }
    // A computer that stopped does not listen any more.
    runCatching { computer.write(answer.toString().toByteArray()) }
    return saved
}

/** Copies exactly [size] bytes: fewer mean that the computer stopped, and more that it did not say the truth. */
internal fun copyAll(from: InputStream, to: OutputStream, size: Long, got: (Int) -> Unit = {}) {
    val piece = ByteArray(PIECE)
    var left = size
    while (left > 0) {
        val read = from.read(piece, 0, minOf(left, piece.size.toLong()).toInt())
        // A cancel shows as the end too, and says so itself.
        got(read.coerceAtLeast(0))
        if (read < 0) throw Unsaved(Why.CUT)
        to.write(piece, 0, read)
        left -= read
    }
    if (from.read() >= 0) throw IOException("The file is longer than the computer said")
}
