package dev.orither.feature.capture

import java.io.OutputStream
import java.nio.ByteBuffer

/** Writes video the way scrcpy's server does, which is what computers read: see `orither_link::video`. */
internal class VideoStream(private val output: OutputStream) {
    private val header = ByteBuffer.allocate(HEADER)

    /** Says that the video is H.264, before anything else. */
    fun open() = output.write("h264".toByteArray())

    /** The pictures have this size from here on. */
    @Synchronized
    fun size(width: Int, height: Int) {
        header.clear()
        header.putInt(SESSION).putInt(width).putInt(height)
        output.write(header.array())
    }

    /**
     * One packet of the encoder: a picture taken at [time] in microseconds, or with [config] what
     * the decoder needs to know before the next one.
     */
    @Synchronized
    fun packet(data: ByteBuffer, time: Long, config: Boolean, key: Boolean) {
        var flags = time and TIME
        if (config) flags = flags or CONFIG
        if (key) flags = flags or KEY
        val length = data.remaining()
        header.clear()
        header.putLong(flags).putInt(length)
        // In one piece, so that a picture does not wait for the packet with its header to be read.
        val bytes = ByteArray(HEADER + length)
        header.array().copyInto(bytes)
        data.get(bytes, HEADER, length)
        output.write(bytes)
    }

    private companion object {
        const val HEADER = 12
        const val SESSION = 1 shl 31
        const val CONFIG = 1L shl 62
        const val KEY = 1L shl 61
        const val TIME = KEY - 1
    }
}
