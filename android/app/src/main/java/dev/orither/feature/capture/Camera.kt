package dev.orither.feature.capture

import android.annotation.SuppressLint
import android.content.Context
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.MediaCodec
import android.os.ParcelFileDescriptor
import android.util.Log
import android.util.Size
import dev.orither.feature.hardware.first
import java.io.IOException
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asExecutor

private const val TAG = "Orither"

/** A program that opens the webcam waits for a whole picture, so there is one every second. */
private const val KEY_FRAME_EVERY_S = 1
private const val PICTURES_A_SECOND = 30
private const val DEFAULT_LONGEST = 1280
private const val DEFAULT_BIT_RATE = 4_000_000

/** Encoders take sides in multiples of this, and a camera only the sizes it names. */
private const val STEP = 8

/** The phone's camera without the engine: the first one, as scrcpy takes it, encoded here. */
internal class Camera(context: Context, options: Map<String, String>, private val ended: () -> Unit) : OwnCapture {
    private val cameras = context.getSystemService(CameraManager::class.java)
    private val longest = options["max_size"]?.toIntOrNull()?.takeIf { it > 0 } ?: DEFAULT_LONGEST
    private val bitRate = options["video_bit_rate"]?.toIntOrNull() ?: DEFAULT_BIT_RATE
    private val video = Channel()

    /** Everything the camera says comes here, one after the other, and some of it after [close]. */
    private val events = Dispatchers.Default.limitedParallelism(1).asExecutor()

    @Volatile
    private var over = false
    private var encoder: Encoder? = null
    private var device: CameraDevice? = null

    override fun attach(channel: Int): ParcelFileDescriptor {
        require(channel == 0) { "a camera has no channel $channel" }
        return video.theirs()
    }

    /** Starts filming, once [HardwareService] holds the camera. */
    @SuppressLint("MissingPermission")
    fun start() {
        val id = checkNotNull(cameras.first()) { "Your phone has no camera." }
        val encoder = open(sizes(id))
        this.encoder = encoder
        thread(name = "camera") {
            try {
                val stream = VideoStream(video.output)
                stream.open()
                encoder.run(stream)
            } catch (_: IOException) {
                // The computer takes no more.
            } catch (failure: RuntimeException) {
                Log.w(TAG, "the camera's video: $failure")
            } finally {
                close()
            }
        }
        cameras.openCamera(id, events, object : CameraDevice.StateCallback() {
            override fun onOpened(camera: CameraDevice) {
                device = camera
                if (over) return camera.close()
                runCatching { film(camera, encoder) }.onFailure { failed("starting it: $it") }
            }

            /** Another app took it, which on Android the one on the screen may. */
            override fun onDisconnected(camera: CameraDevice) = failed("another app took it")

            override fun onError(camera: CameraDevice, error: Int) = failed("error $error")
        })
    }

    private fun film(camera: CameraDevice, encoder: Encoder) {
        val session = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(session: CameraCaptureSession) {
                val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply { addTarget(encoder.surface) }
                // It may have been closed this moment.
                runCatching { session.setRepeatingRequest(request.build(), null, null) }.onFailure { failed("filming: $it") }
            }

            override fun onConfigureFailed(session: CameraCaptureSession) = failed("it takes no ${encoder.width}x${encoder.height}")
        }
        camera.createCaptureSession(
            SessionConfiguration(SessionConfiguration.SESSION_REGULAR, listOf(OutputConfiguration(encoder.surface)), events, session),
        )
    }

    /** The sizes the camera films in that are no longer than asked for, the largest first. */
    private fun sizes(id: String): List<Size> {
        val all = cameras.getCameraCharacteristics(id).get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
            ?.getOutputSizes(MediaCodec::class.java).orEmpty()
        return all.filter { it.width <= longest && it.height <= longest && it.width % STEP == 0 && it.height % STEP == 0 }
            .sortedWith(compareByDescending(Size::getWidth).thenByDescending(Size::getHeight))
    }

    private fun open(sizes: List<Size>): Encoder {
        for (size in sizes) Encoder.exactly(size.width, size.height, bitRate, KEY_FRAME_EVERY_S, PICTURES_A_SECOND)?.let { return it }
        error("Your phone's camera gives no video that Orither can use.")
    }

    private fun failed(why: String) {
        if (!over) Log.w(TAG, "the camera: $why")
        close()
    }

    @Synchronized
    override fun close() {
        if (over) return
        over = true
        encoder?.stop()
        events.execute { device?.close() }
        video.close()
        ended()
    }
}
