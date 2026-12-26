package dev.orither.feature.share

import dev.orither.feature.flag
import dev.orither.feature.textOrNull
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

private const val PIECE = 64 * 1024

/** What the computer is told about a file before its bytes (`share/file`). */
@Serializable
internal data class Parcel(
    val name: String,
    /** How long the file is, so that the computer knows a whole one from one that was cut. */
    val size: Long,
    /** The same for every file sent together. */
    val batch: String,
    val index: Int,
    val count: Int,
)

/** The computer has the connection but did not take the file. [message] says why, in its words. */
internal class Refused(message: String) : IOException(message)

/** Somebody cancelled at the computer: neither this file nor the others of its batch are wanted. */
internal class CalledOff : IOException("cancelled on the computer")

/**
 * Sends [size] bytes of [file] to a computer and returns the name it gave the file. [end] says on
 * the way out that nothing more follows, while the answer still comes in on [answer]. The computer
 * may answer before it has everything, when it has no room for it or somebody cancelled there.
 */
internal fun deliver(file: InputStream, size: Long, out: OutputStream, end: () -> Unit, answer: InputStream, onSent: (Int) -> Unit): String {
    val piece = ByteArray(PIECE)
    var left = size
    var broken: IOException? = null
    while (left > 0 && broken == null) {
        val read = file.read(piece, 0, minOf(left, piece.size.toLong()).toInt())
        // The computer still waits for the rest, so there is no answer to read.
        if (read < 0) throw IOException("the file ended early")
        try {
            out.write(piece, 0, read)
        } catch (failure: IOException) {
            broken = failure
        }
        left -= read
        onSent(read)
    }
    if (broken == null) end()
    // A computer that answers before it has everything then ends the stream: its words come first, and an error after them.
    val said = ByteArrayOutputStream()
    runCatching { answer.copyTo(said) }
    val body = runCatching { Json.parseToJsonElement(said.toString()) }.getOrNull()
    if (body?.flag("cancelled") == true) throw CalledOff()
    body?.textOrNull("error")?.let { throw Refused(it) }
    broken?.let { throw it }
    return body?.textOrNull("saved") ?: throw IOException("the computer did not say that it has the file")
}
