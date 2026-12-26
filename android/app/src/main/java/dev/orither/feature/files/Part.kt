package dev.orither.feature.files

import android.os.ParcelFileDescriptor
import android.system.Os
import android.system.OsConstants
import dev.orither.feature.textOrNull
import dev.orither.link.LinkStream
import java.io.InputStream
import java.io.OutputStream
import kotlinx.serialization.json.JsonElement

private const val PIECE = 64 * 1024

/**
 * Sends [file] to the computer, or what [body] asks for of it: from the byte `from` on, and at most
 * `count` bytes, as when a video plays there from its middle. Takes ownership of [file].
 */
internal fun LinkStream.send(file: ParcelFileDescriptor, body: JsonElement) {
    val from = body.textOrNull("from")?.toLong() ?: 0
    val count = body.textOrNull("count")?.toLong()
    if (from > 0) Os.lseek(file.fileDescriptor, from, OsConstants.SEEK_SET)
    if (count == null) return send(file)
    send { to -> ParcelFileDescriptor.AutoCloseInputStream(file).use { copySome(it, to, count) } }
}

/** Copies [count] bytes, or as many as there are. */
internal fun copySome(from: InputStream, to: OutputStream, count: Long) {
    val piece = ByteArray(PIECE)
    var left = count
    while (left > 0) {
        val read = from.read(piece, 0, minOf(left, PIECE.toLong()).toInt())
        if (read < 0) return
        to.write(piece, 0, read)
        left -= read
    }
}
