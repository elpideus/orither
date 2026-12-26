package dev.orither.link

import android.os.ParcelFileDescriptor
import java.io.OutputStream
import kotlin.concurrent.thread

/** A byte stream to the other device. Attach it to exactly one thing, or [close] it. */
class LinkStream internal constructor(private val handle: Long) {

    /** The local end of a new socket that carries the stream both ways. */
    fun socket(): ParcelFileDescriptor {
        val (mine, theirs) = ParcelFileDescriptor.createSocketPair()
        attach(theirs)
        return mine
    }

    /** Carries the stream both ways through an existing socket. Takes ownership of [socket]. */
    fun attach(socket: ParcelFileDescriptor) = Native.pump(handle, socket.detachFd())

    /**
     * Sends what a capture puts into [socket], such as sound, to [peer]. It ends with the capture, or
     * once the computer wants no more, or takes nothing for 5 seconds, as when it fell asleep, so that
     * [isOpen] says whether anybody has it. Takes ownership of [socket].
     */
    fun attachCapture(socket: ParcelFileDescriptor, peer: String) = Native.pumpOut(handle, socket.detachFd(), peer)

    /**
     * Sends a capture's video from [socket], paced so that it stays live however slow
     * the link is. Only for a computer that asked for that. A [camera]'s ends as [attachCapture]
     * does, while a window waits for its picture to come back. Takes ownership of [socket].
     */
    fun attachVideo(socket: ParcelFileDescriptor, camera: Boolean) = Native.pumpVideo(handle, socket.detachFd(), camera)

    /**
     * Takes the computer's paced video (the Wireless Monitor): the returned socket gives
     * the codec id, then scrcpy's packets, and the link confirms every read so that the
     * computer keeps the video live.
     */
    fun receiveVideo(): ParcelFileDescriptor {
        val (mine, theirs) = ParcelFileDescriptor.createSocketPair()
        Native.receiveVideo(handle, theirs.detachFd())
        return mine
    }

    /**
     * Sends the rest of [file], then ends the stream. It breaks off instead where the file cannot be
     * read on, so that the computer does not take a part for all of it. Takes ownership of [file].
     */
    fun send(file: ParcelFileDescriptor) = Native.sendFile(handle, file.detachFd())

    /** Sends whatever [write] produces, on a thread of its own, then ends the stream, or breaks it off if [write] fails. */
    fun send(write: (OutputStream) -> Unit) {
        val (reader, writer) = ParcelFileDescriptor.createPipe()
        send(reader)
        thread(isDaemon = true) {
            ParcelFileDescriptor.AutoCloseOutputStream(writer).use { to -> runCatching { write(to) }.onFailure { close() } }
        }
    }

    /** Whether it has not ended yet. */
    val isOpen: Boolean get() = Native.streamOpen(handle)

    /** Ends the stream at once, also while something carries it. */
    fun close() = Native.dropStream(handle)
}

class LinkException(message: String) : Exception(message)
