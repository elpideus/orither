package dev.orither.feature.capture

import android.os.ParcelFileDescriptor

/** One of a capture's byte streams: this app's end and the one the link carries. */
internal class Channel {
    private val pair = ParcelFileDescriptor.createSocketPair()
    val output = ParcelFileDescriptor.AutoCloseOutputStream(pair[0])
    val input = ParcelFileDescriptor.AutoCloseInputStream(pair[0])
    private var given = false

    @Synchronized
    fun theirs(): ParcelFileDescriptor {
        check(!given) { "this channel is taken" }
        given = true
        return pair[1]
    }

    @Synchronized
    fun close() {
        // Reads and writes that wait here end only once the connection does.
        pair[0].end()
        pair[0].close()
        if (!given) pair[1].close()
        given = true
    }
}
