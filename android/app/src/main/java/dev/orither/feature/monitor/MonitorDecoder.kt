package dev.orither.feature.monitor

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.util.Log
import android.view.Surface
import java.io.BufferedInputStream
import java.io.DataInputStream
import java.io.EOFException
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Decodes the computer's monitor onto a surface as soon as each picture arrives.
 *
 * The stream is scrcpy's framing, as the computer's pacer sends it: a four-byte codec id,
 * then twelve-byte headers (flags and time, then length) and their data. SPS/PPS come in a
 * config packet of their own, before every key frame; a header with every flag says the
 * computer dropped pictures and a key frame follows, which needs nothing from here.
 *
 * MediaCodec runs asynchronously, its callbacks on a thread at display priority, and every
 * decoded picture is rendered the moment it is ready: waiting for the next packet to drain
 * outputs would cost a frame. Low-latency decoding is asked for where the decoder has it,
 * and through the vendor keys Moonlight uses where it might.
 */
class MonitorDecoder(
    private val surface: Surface,
    input: InputStream,
    private val onSize: (width: Int, height: Int) -> Unit,
) {
    private val data = DataInputStream(BufferedInputStream(input, 1 shl 16))
    private val callbacks = HandlerThread("monitor decoder", Process.THREAD_PRIORITY_URGENT_DISPLAY).apply { start() }
    private val free = LinkedBlockingQueue<Int>()
    private var codec: MediaCodec? = null
    @Volatile private var stopped = false
    @Volatile private var broken = false

    /**
     * Reads and decodes until the stream ends or [stop]. False if this phone could not decode it, so
     * that starting again would not help. Run it on a thread of its own.
     */
    fun run(): Boolean {
        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
        try {
            val id = data.readInt()
            check(id == H264) { "the computer sent codec ${Integer.toHexString(id)}" }
            val head = ByteArray(HEADER)
            var size: Pair<Int, Int>? = null
            while (!stopped) {
                data.readFully(head)
                val flags = head[0].toInt() and 0xff
                if (flags and SKIPPED == SKIPPED) continue
                if (flags and SESSION != 0) {
                    val next = int(head, 4) to int(head, 8)
                    if (next != size) {
                        size = next
                        restart(next.first, next.second)
                        onSize(next.first, next.second)
                    }
                    continue
                }
                val bytes = ByteArray(int(head, 8))
                data.readFully(bytes)
                val pts = long(head) and PTS
                val config = flags and CONFIG != 0
                queue(bytes, pts, if (config) MediaCodec.BUFFER_FLAG_CODEC_CONFIG else if (flags and KEY != 0) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
            }
        } catch (_: EOFException) {
        } catch (e: IOException) {
            // The stream closed under it: stop() did, or the link went away.
            if (!stopped) Log.i(TAG, "the video stopped: ${e.message}")
        } catch (e: RuntimeException) {
            // MediaCodec's words for all that goes wrong, also for a surface that is no longer there.
            Log.w(TAG, "the video cannot be decoded", e)
            broken = true
        } finally {
            close()
        }
        return stopped || !broken
    }

    private fun queue(bytes: ByteArray, pts: Long, flags: Int) {
        val codec = codec ?: return
        // A decoder that keeps every buffer is stuck; waiting longer would only add delay.
        val index = free.poll(500, TimeUnit.MILLISECONDS) ?: return
        val buffer = runCatching { codec.getInputBuffer(index) }.getOrNull() ?: return
        buffer.clear()
        buffer.put(bytes)
        codec.queueInputBuffer(index, 0, bytes.size, pts, flags)
    }

    private fun restart(width: Int, height: Int) {
        letGo()
        free.clear()
        open(width, height)
    }

    private fun open(width: Int, height: Int) {
        val name = MediaCodecList(MediaCodecList.REGULAR_CODECS).findDecoderForFormat(
            MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height),
        )
        val codec = try {
            if (name != null) MediaCodec.createByCodecName(name) else MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        } catch (e: IOException) {
            // Not the stream's: the decoder is all that this phone has, and somebody else may hold it.
            throw IllegalStateException(e)
        }
        // At once, so that it is let go of however starting it ends.
        this.codec = codec
        val lowLatency = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            codec.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC)
                .isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)
        codec.setCallback(object : MediaCodec.Callback() {
            override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {
                free.put(index)
            }

            override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
                // At once: SurfaceFlinger shows the newest, so nothing waits behind it.
                runCatching { codec.releaseOutputBuffer(index, true) }
            }

            override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
                Log.w(TAG, "decoder error", e)
                // One that cannot go on, as when its surface went away, ends the reading too.
                if (e.isTransient || e.isRecoverable) return
                broken = true
                runCatching { data.close() }
            }

            override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {}
        }, Handler(callbacks.looper))
        val vendor = runCatching { configure(codec, width, height, lowLatency, vendorKeys = true) }
        if (vendor.isFailure) {
            // Some decoders refuse keys they do not know.
            configure(codec, width, height, lowLatency, vendorKeys = false)
        }
        codec.start()
        Log.i(TAG, "${codec.name} at ${width}x$height, low latency ${if (lowLatency) "built in" else "asked by vendor keys"}")
    }

    private fun configure(codec: MediaCodec, width: Int, height: Int, lowLatency: Boolean, vendorKeys: Boolean) {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height)
        if (lowLatency && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        format.setInteger(MediaFormat.KEY_PRIORITY, 0)
        if (vendorKeys) {
            for (key in VENDOR_LOW_LATENCY) format.setInteger(key, 1)
        }
        codec.configure(format, surface, null, 0)
    }

    fun stop() {
        stopped = true
        runCatching { data.close() }
    }

    private fun close() {
        letGo()
        callbacks.quitSafely()
    }

    private fun letGo() {
        codec?.let {
            // One that never started cannot stop, and holds the phone's decoder all the same.
            runCatching { it.stop() }
            runCatching { it.release() }
        }
        codec = null
    }

    companion object {
        private const val TAG = "MonitorDecoder"
        private const val H264 = 0x68323634 // "h264"
        private const val HEADER = 12
        private const val SESSION = 0x80
        private const val CONFIG = 0x40
        private const val KEY = 0x20
        private const val SKIPPED = 0xE0
        private const val PTS = (1L shl 61) - 1

        /** Qualcomm, Exynos, and others, as Moonlight sets them. */
        private val VENDOR_LOW_LATENCY = listOf(
            "vendor.qti-ext-dec-low-latency.enable",
            "vendor.rtc-ext-dec-low-latency.enable",
            "vendor.low-latency.enable",
            "vdec-lowlatency",
        )

        private fun int(bytes: ByteArray, at: Int): Int =
            (bytes[at].toInt() and 0xff shl 24) or (bytes[at + 1].toInt() and 0xff shl 16) or
                (bytes[at + 2].toInt() and 0xff shl 8) or (bytes[at + 3].toInt() and 0xff)

        private fun long(bytes: ByteArray): Long =
            (int(bytes, 0).toLong() and 0xffffffffL shl 32) or (int(bytes, 4).toLong() and 0xffffffffL)
    }
}
