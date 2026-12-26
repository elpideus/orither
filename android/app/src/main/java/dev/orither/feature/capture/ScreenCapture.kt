package dev.orither.feature.capture

import android.content.Context
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.PowerManager
import android.util.DisplayMetrics
import android.util.Log
import android.view.Display
import dev.orither.feature.access.Switches
import dev.orither.feature.control.Place
import dev.orither.feature.control.Steering
import dev.orither.feature.control.passes
import java.io.IOException
import kotlin.concurrent.thread

private const val KEY_FRAME_EVERY_S = 10

/** Long enough for the longest film, in case the app never gets to let go. */
private const val AWAKE_FOR_MS = 6 * 60 * 60 * 1000L

/**
 * The phone's screen on its way to one computer window without the engine: Android's projection,
 * encoded here, in the form scrcpy's server gives it, and the window's touches and keys back.
 */
internal class ScreenCapture(
    private val context: Context,
    private val switches: Switches,
    options: Map<String, String>,
    /** Told once it has ended, however it did. */
    private val ended: () -> Unit,
) : OwnCapture {
    private val longest = options["max_size"]?.toIntOrNull() ?: 0
    private val wakes = options["power_on"] != "false"

    @Volatile
    private var bitRate = options["video_bit_rate"]?.toIntOrNull() ?: DEFAULT_BIT_RATE
    private val video = Channel()
    private val control = Channel()
    private val displays = context.getSystemService(DisplayManager::class.java)
    private val steering = Steering(context, ::place, ::screen)

    @Volatile
    private var encoder: Encoder? = null

    @Volatile
    private var over = false

    /** Whether it has a projection, or still waits for one. */
    @Volatile
    var begun = false
        private set
    private var shown = Place(0, 0)

    @Suppress("DEPRECATION")
    private val awake = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.SCREEN_DIM_WAKE_LOCK, "orither:screen")

    /** Turning or unfolding the phone changes its size, and the video's with it. */
    private val turned = object : DisplayManager.DisplayListener {
        override fun onDisplayChanged(display: Int) {
            if (display == Display.DEFAULT_DISPLAY && screen() != shown) encoder?.stop()
        }

        override fun onDisplayAdded(display: Int) = Unit
        override fun onDisplayRemoved(display: Int) = Unit
    }

    /** The computer's end of the video, or of what it steers with. */
    override fun attach(channel: Int): ParcelFileDescriptor = when (channel) {
        0 -> video.theirs()
        1 -> control.theirs()
        else -> error("a screen has no channel $channel")
    }

    /** Starts the video. [close] ends it. */
    fun start(projection: Projection) {
        begun = true
        if (wakes) steering.wake()
        awake.acquire(AWAKE_FOR_MS)
        displays.registerDisplayListener(turned, Handler(Looper.getMainLooper()))
        thread(name = "screen") {
            try {
                record(projection)
            } catch (_: IOException) {
                // The computer closed its window.
            } catch (failure: RuntimeException) {
                Log.w("Orither", "the screen's video: $failure")
            } finally {
                encoder?.let { projection.hide(it.surface) }
                close()
            }
        }
        thread(name = "steering") {
            try {
                val messages = MessageReader(control.input)
                while (true) follow(messages.next()?.message ?: break, projection)
            } catch (failure: Exception) {
                if (!over) Log.w("Orither", "steering the screen: $failure")
            }
            close()
        }
    }

    private fun record(projection: Projection) {
        val stream = VideoStream(video.output)
        stream.open()
        while (!over) {
            shown = screen()
            val (width, height) = fitted(shown.x, shown.y, longest)
            val next = Encoder.open(width, height, bitRate, KEY_FRAME_EVERY_S)
            encoder = next
            projection.show(next.surface, next.width, next.height)
            next.run(stream)
        }
    }

    private fun follow(message: Message, projection: Projection) {
        when (message) {
            Message.ResetVideo -> {
                encoder?.wholePicture()
                projection.redraw()
            }
            is Message.BitRate -> {
                bitRate = message.bitsPerSecond
                encoder?.bitRate(bitRate)
            }
            else -> if (switches.passes(message)) steering.take(message)
        }
    }

    private fun place(spot: Spot): Place? {
        val encoder = encoder ?: return null
        // A place in a picture of before the phone was turned means nothing now.
        if (spot.width != encoder.width || spot.height != encoder.height) return null
        return Place(
            (spot.x * shown.x / spot.width).coerceIn(0, shown.x - 1),
            (spot.y * shown.y / spot.height).coerceIn(0, shown.y - 1),
        )
    }

    private fun screen(): Place {
        val size = DisplayMetrics()
        @Suppress("DEPRECATION")
        displays.getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(size)
        return Place(size.widthPixels, size.heightPixels)
    }

    @Synchronized
    override fun close() {
        if (over) return
        over = true
        encoder?.stop()
        displays.unregisterDisplayListener(turned)
        if (awake.isHeld) awake.release()
        steering.close()
        video.close()
        control.close()
        ended()
    }

    private companion object {
        const val DEFAULT_BIT_RATE = 8_000_000
    }
}
