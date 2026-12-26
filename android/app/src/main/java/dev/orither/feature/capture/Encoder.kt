package dev.orither.feature.capture

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.util.Log
import android.view.Surface
import java.nio.ByteBuffer

private const val TAG = "Orither"
private const val FRAMES_A_SECOND = 60

/** A still screen draws nothing, and the last pictures of a movement need one more to come out sharp. */
private const val REPEAT_STILL_AFTER_US = 100_000L

/** The longest sides to try where an encoder refuses the one asked for, as scrcpy does. */
private val SMALLER = listOf(1920, 1600, 1280, 1024, 800)

/** Encodes what is drawn on [surface] as H.264, until [stop]. [run] does the work, on the thread that calls it. */
internal class Encoder private constructor(private val codec: MediaCodec, val width: Int, val height: Int) {
    val surface: Surface = codec.createInputSurface()

    @Volatile
    private var stopped = false
    private var config: ByteArray? = null

    @Volatile
    private var again = false

    /** Writes everything the encoder makes to [out]. Returns once it was told to stop. */
    fun run(out: VideoStream) {
        val info = MediaCodec.BufferInfo()
        out.size(width, height)
        codec.start()
        try {
            while (!stopped) {
                val index = codec.dequeueOutputBuffer(info, WAIT_US)
                if (index < 0) continue
                try {
                    val data = codec.getOutputBuffer(index)
                    if (data != null && info.size > 0) write(out, data, info)
                } finally {
                    codec.releaseOutputBuffer(index, false)
                }
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return
            }
        } catch (failure: IllegalStateException) {
            // Stopping the encoder from another thread ends the wait this way.
            if (!stopped) throw failure
        } finally {
            surface.release()
            codec.release()
        }
    }

    private fun write(out: VideoStream, data: ByteBuffer, info: MediaCodec.BufferInfo) {
        val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
        if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
            config = ByteArray(data.remaining()).also { data.duplicate().get(it) }
        } else if (key && again) {
            // Whoever asked for a whole picture may have missed this too.
            again = false
            config?.let { out.packet(ByteBuffer.wrap(it), 0, config = true, key = false) }
        }
        out.packet(data, info.presentationTimeUs, info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0, key)
    }

    /** Makes the next picture one that needs none before it. */
    fun wholePicture() {
        again = true
        set(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)
    }

    fun bitRate(bitsPerSecond: Int) = set(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, bitsPerSecond)

    private fun set(key: String, value: Int) {
        // It may have ended this moment.
        runCatching { codec.setParameters(Bundle().apply { putInt(key, value) }) }
    }

    fun stop() {
        stopped = true
        runCatching { codec.signalEndOfInputStream() }
    }

    companion object {
        private const val WAIT_US = 500_000L

        /**
         * An encoder for pictures of [width] by [height], or of the same shape and as large as
         * this phone's encoder takes.
         */
        fun open(width: Int, height: Int, bitRate: Int, keyFrameEvery: Int): Encoder {
            for (longest in listOf(maxOf(width, height)) + SMALLER.filter { it < maxOf(width, height) }) {
                val (w, h) = fitted(width, height, longest)
                exactly(w, h, bitRate, keyFrameEvery)?.let { return it }
            }
            error("this phone cannot encode its screen")
        }

        /** An encoder for pictures of just this size, or null where this phone has none. */
        fun exactly(width: Int, height: Int, bitRate: Int, keyFrameEvery: Int, frameRate: Int = FRAMES_A_SECOND): Encoder? {
            val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
            return try {
                codec.configure(format(width, height, bitRate, keyFrameEvery, frameRate), null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                Encoder(codec, width, height)
            } catch (failure: Exception) {
                Log.w(TAG, "no encoder for ${width}x$height: $failure")
                codec.release()
                null
            }
        }

        private fun format(width: Int, height: Int, bitRate: Int, keyFrameEvery: Int, frameRate: Int) =
            MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                setInteger(MediaFormat.KEY_BIT_RATE, bitRate)
                setInteger(MediaFormat.KEY_FRAME_RATE, frameRate)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, keyFrameEvery)
                setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                setInteger(MediaFormat.KEY_PRIORITY, 0)
                setInteger(MediaFormat.KEY_LATENCY, 1)
                setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, REPEAT_STILL_AFTER_US)
            }
    }
}

/** Encoders take sides in multiples of this. */
private const val STEP = 8

/** The size of [width] by [height] made to fit in [longest], in steps an encoder takes. Never larger than it was. */
internal fun fitted(width: Int, height: Int, longest: Int): Pair<Int, Int> {
    val side = maxOf(width, height)
    val scale = if (longest in 1 until side) longest / side.toDouble() else 1.0
    fun step(length: Int) = ((length * scale).toInt() / STEP * STEP).coerceAtLeast(STEP)
    return step(width) to step(height)
}
