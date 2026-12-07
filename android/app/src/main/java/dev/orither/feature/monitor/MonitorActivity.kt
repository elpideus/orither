package dev.orither.feature.monitor

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.util.DisplayMetrics
import android.util.Log
import android.view.InputDevice
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import dev.orither.link.Link
import dev.orither.link.LinkService
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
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
 * Orientation stays as it was when it opened; swiping from an edge shows the system bars,
 * and Back ends the monitor.
 */
class MonitorActivity : ComponentActivity(), SurfaceHolder.Callback {
    private lateinit var view: SurfaceView
    private var peer: String? = null
    private var session: Long? = null
    private var decoder: MonitorDecoder? = null
    private var input: MonitorInput? = null
    private var wifi: WifiManager.WifiLock? = null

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
        view = SurfaceView(this)
        setContentView(view)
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
        }.also { decoder = it }
        thread(name = "monitor video", isDaemon = true) {
            decoder.run()
            runOnUiThread { if (!isFinishing) finish() }
        }
        val socket = withContext(Dispatchers.IO) { Link.open(peer, ID, "input", body).socket() }
        input = MonitorInput(ParcelFileDescriptor.AutoCloseOutputStream(socket))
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

    private fun fail(why: String) {
        Toast.makeText(this, why, Toast.LENGTH_LONG).show()
        finish()
    }

    companion object {
        private const val TAG = "MonitorActivity"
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
