package dev.orither.feature.monitor

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.util.DisplayMetrics
import android.util.Log
import android.view.Gravity
import android.view.InputDevice
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.TextView
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import dev.orither.R
import dev.orither.link.Link
import dev.orither.link.LinkService
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put

/**
 * The phone or tablet as a monitor of the computer: the whole screen shows a monitor the
 * computer made for it, at this screen's own pixel size, and touch, pen and mouse go back.
 * Orientation stays as it was when it opened, until the person turns the monitor on the
 * computer: the screen turns with it. A resolution of another shape shows whole, with bars.
 * Swiping from an edge shows the system bars, and Back ends the monitor.
 */
class MonitorActivity : ComponentActivity(), SurfaceHolder.Callback {
    private lateinit var view: PictureView
    private lateinit var note: TextView
    private var peer: String? = null
    private var session: Long? = null
    private var decoder: MonitorDecoder? = null
    private var input: MonitorInput? = null
    private var wifi: WifiManager.WifiLock? = null

    /** Times in a row the monitor was opened again by itself, since its last picture. */
    private var resumes = 0

    @SuppressLint("ClickableViewAccessibility")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        LinkService.start(this)
        open = this
        peer = intent.getStringExtra(EXTRA_PEER) ?: Link.activePeer?.id
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.attributes = window.attributes.apply {
            layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        WindowCompat.setDecorFitsSystemWindows(window, false)
        view = PictureView(this)
        // Until the first picture: the computer may be asking its user.
        note = TextView(this).apply {
            setText(R.string.monitor_waiting)
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
            setPadding(64, 0, 64, 0)
        }
        setContentView(FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            addView(view, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT, Gravity.CENTER))
            addView(note, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        })
        WindowCompat.getInsetsController(window, view).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        view.holder.addCallback(this)
        view.setOnTouchListener { touched, event ->
            input?.touch(event, touched.width, touched.height)
            true
        }
        view.setOnGenericMotionListener { touched, event -> input?.generic(event, touched.width, touched.height) ?: false }
        @Suppress("DEPRECATION")
        wifi = (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager)
            .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "orither:monitor")
            .apply { setReferenceCounted(false) }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            holder.surface.setFrameRate(60f, android.view.Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
        }
        val peer = peer ?: return fail("No computer is connected.")
        // Touch and pen samples come as they happen, not batched to the next frame.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_POINTER)
        lifecycleScope.launch {
            runCatching { open(peer, holder) }.onFailure { fail(it.message ?: "The computer could not make a monitor.") }
        }
    }

    private suspend fun open(peer: String, holder: SurfaceHolder) {
        val (width, height) = screenPixels()
        val started = Link.call(peer, ID, "start", buildJsonObject {
            put("width", width)
            put("height", height)
            put("density", resources.displayMetrics.densityDpi)
        }) as JsonObject
        val session = started["session"]!!.jsonPrimitive.long.also { session = it }
        val body = buildJsonObject { put("session", session) }
        val video = Link.open(peer, ID, "video", body).receiveVideo()
        val decoder = MonitorDecoder(holder.surface, ParcelFileDescriptor.AutoCloseInputStream(video)) { width, height ->
            Log.i(TAG, "the monitor is ${width}x$height")
            runOnUiThread {
                note.visibility = View.GONE
                resumes = 0
                fit(width, height)
            }
        }.also { decoder = it }
        thread(name = "monitor video", isDaemon = true) {
            decoder.run()
            runOnUiThread { if (!isFinishing && this.decoder === decoder) resume(peer, holder) }
        }
        val socket = withContext(Dispatchers.IO) { Link.open(peer, ID, "input", body).socket() }
        input = MonitorInput(ParcelFileDescriptor.AutoCloseOutputStream(socket))
    }

    /**
     * The pictures stopped while the monitor stays: the link moved to or from a cable, or was
     * away for a moment. The computer keeps the monitor for a while, so opening it again gets
     * the same one back, with its windows where they were.
     */
    private fun resume(peer: String, holder: SurfaceHolder) {
        decoder = null
        input?.close()
        input = null
        if (resumes >= MOST_RESUMES) return fail(getString(R.string.monitor_lost))
        resumes++
        note.setText(R.string.monitor_resuming)
        note.visibility = View.VISIBLE
        lifecycleScope.launch {
            delay(RESUME_AFTER_MS)
            if (isFinishing || !holder.surface.isValid) return@launch
            runCatching { open(peer, holder) }.onFailure { resume(peer, holder) }
        }
    }

    /**
     * Shows a picture of this size whole, and turns the screen to its shape: the computer's
     * monitor was turned upright or on its side, or given another resolution.
     */
    private fun fit(width: Int, height: Int) {
        view.aspect = width.toFloat() / height
        val (screenWidth, screenHeight) = screenPixels()
        val lying = width > height
        if (width != height && lying != (screenWidth > screenHeight)) {
            requestedOrientation = if (lying) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        }
    }

    /** The whole window in physical pixels, under the bars too, which are hidden. */
    private fun screenPixels(): Pair<Int, Int> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bounds = windowManager.currentWindowMetrics.bounds
            return bounds.width() to bounds.height()
        }
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        windowManager.defaultDisplay.getRealMetrics(metrics)
        return metrics.widthPixels to metrics.heightPixels
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        decoder?.stop()
        decoder = null
    }

    override fun onResume() {
        super.onResume()
        wifi?.acquire()
    }

    override fun onPause() {
        super.onPause()
        wifi?.release()
    }

    override fun onDestroy() {
        super.onDestroy()
        if (open === this) open = null
        input?.close()
        decoder?.stop()
        val peer = peer
        val session = session
        if (peer != null && session != null) {
            runCatching { Link.notify(peer, ID, "stop", buildJsonObject { put("session", session) }) }
        }
    }

    /** The computer says the pictures cannot start, and why: trying again would not help. */
    fun failed(why: String) {
        decoder?.stop()
        decoder = null
        fail(why)
    }

    private fun fail(why: String) {
        Toast.makeText(this, why, Toast.LENGTH_LONG).show()
        finish()
    }

    /** The picture, as large as fits with the monitor's shape, the rest black. */
    private class PictureView(context: Context) : SurfaceView(context) {
        /** Width over height; 0 fills the screen. */
        var aspect = 0f
            set(value) {
                if (field == value) return
                field = value
                requestLayout()
            }

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val width = MeasureSpec.getSize(widthMeasureSpec)
            val height = MeasureSpec.getSize(heightMeasureSpec)
            val screen = if (height > 0) width.toFloat() / height else 0f
            // Sides rounded to multiples of 8 leave the shape a hair off: no bars for that.
            if (aspect <= 0f || screen == 0f || abs(screen / aspect - 1f) < NEAR) return setMeasuredDimension(width, height)
            if (screen > aspect) {
                setMeasuredDimension((height * aspect).roundToInt(), height)
            } else {
                setMeasuredDimension(width, (width / aspect).roundToInt())
            }
        }
    }

    companion object {
        private const val TAG = "MonitorActivity"
        /** How far the picture's shape may be from the screen's and still fill it. */
        private const val NEAR = 0.02f
        private const val MOST_RESUMES = 5
        private const val RESUME_AFTER_MS = 800L
        const val ID = "monitor"
        const val EXTRA_PEER = "peer"

        /** Ends whichever monitor is open, when the computer says it ended. */
        @Volatile var open: MonitorActivity? = null

        fun start(context: Context, peer: String) {
            context.startActivity(
                Intent(context, MonitorActivity::class.java)
                    .putExtra(EXTRA_PEER, peer)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}
