package dev.orither.feature.capture

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.ParcelFileDescriptor
import android.util.Log
import java.io.IOException
import kotlin.concurrent.thread

private const val SAMPLE_RATE = 48_000
private const val CHANNELS = AudioFormat.CHANNEL_IN_STEREO
private const val ENCODING = AudioFormat.ENCODING_PCM_16BIT

/** 20 ms of sound: two channels of two bytes. */
private const val READ = SAMPLE_RATE / 50 * 4

/** The phone's microphone without the engine: 16-bit stereo at 48 kHz, with nothing around it. */
internal class Microphone(private val ended: () -> Unit) : OwnCapture {
    private val sound = Channel()

    @Volatile
    private var over = false

    override fun attach(channel: Int): ParcelFileDescriptor {
        require(channel == 0) { "a microphone has no channel $channel" }
        return sound.theirs()
    }

    /** Starts listening, once [HardwareService] holds the microphone. */
    @SuppressLint("MissingPermission")
    fun start() {
        val record = AudioRecord(
            MediaRecorder.AudioSource.MIC, SAMPLE_RATE, CHANNELS, ENCODING,
            maxOf(AudioRecord.getMinBufferSize(SAMPLE_RATE, CHANNELS, ENCODING), READ * 4),
        )
        try {
            check(record.state == AudioRecord.STATE_INITIALIZED) { "Your phone's microphone isn't free." }
            record.startRecording()
        } catch (failure: Exception) {
            record.release()
            throw failure
        }
        thread(name = "microphone") {
            val buffer = ByteArray(READ)
            try {
                while (!over) {
                    val count = record.read(buffer, 0, buffer.size)
                    if (count < 0) throw IOException("the microphone stopped: $count")
                    sound.output.write(buffer, 0, count)
                }
            } catch (failure: IOException) {
                // Also how a computer that takes no more ends it.
                if (!over) Log.i("Orither", "microphone: ${failure.message}")
            } finally {
                record.release()
                close()
            }
        }
    }

    @Synchronized
    override fun close() {
        if (over) return
        over = true
        sound.close()
        ended()
    }
}
