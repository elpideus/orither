package dev.orither.feature.hardware

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.ParcelFileDescriptor
import android.system.Os
import android.system.OsConstants
import android.system.StructPollfd
import dev.orither.feature.Feature
import dev.orither.feature.access.What
import dev.orither.feature.access.inUse
import dev.orither.link.LinkStream
import java.io.FileInputStream
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement

private const val SAMPLE_RATE = 48_000
private const val READ_SIZE = 3840

/** Without sound for this long, the computer plays nothing here for now. */
private const val QUIET_MS = 3_000

/**
 * Plays what the computer sends: 16-bit stereo at 48 kHz. The computer keeps the stream open for as
 * long as its speaker of this name is there, mostly without a sound. Only while one comes does this
 * play, which keeps the phone from sleeping, and only then is it something that happens now.
 */
internal class Speaker : Feature {
    override val id = "speaker"

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        val socket = stream.socket()
        withContext(Dispatchers.IO) {
            ParcelFileDescriptor.AutoCloseInputStream(socket).use { sound ->
                val buffer = ByteArray(READ_SIZE)
                while (true) {
                    val first = sound.read(buffer)
                    if (first < 0 || !play(sound, buffer, first, peer, stream)) break
                }
            }
        }
    }

    /** Plays from the [first] bytes in [buffer] on until it is quiet. False once the stream has ended. */
    private fun play(sound: FileInputStream, buffer: ByteArray, first: Int, peer: String, stream: LinkStream): Boolean {
        val playing = AtomicBoolean(true)
        inUse.add(What.SPEAKER, peer, { playing.get() && stream.isOpen }) { stream.close() }
        val track = track()
        try {
            track.play()
            var count = first
            while (count >= 0) {
                track.write(buffer, 0, count)
                if (!sound.comesWithin(QUIET_MS)) return true
                count = sound.read(buffer)
            }
            return false
        } finally {
            playing.set(false)
            track.stop()
            track.release()
        }
    }

    /** Whether there is something to read in time, the end of the stream included. */
    private fun FileInputStream.comesWithin(ms: Int): Boolean =
        Os.poll(arrayOf(StructPollfd().also { it.fd = fd; it.events = OsConstants.POLLIN.toShort() }), ms) != 0

    private fun track(): AudioTrack {
        val format = AudioFormat.Builder()
            .setSampleRate(SAMPLE_RATE)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
            .build()
        val attributes = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
        return AudioTrack.Builder()
            .setAudioFormat(format)
            .setAudioAttributes(attributes)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .build()
    }
}
