package dev.orither.feature.capture

import android.content.Context
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.os.Handler
import android.os.Looper
import android.view.Surface
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** How long Android's question may stay on the phone. */
private const val ANSWER_WITHIN_MS = 120_000L

/** How long Android may take to say that it has the screen back. */
private const val BACK_WITHIN_MS = 3_000L

/** The person said no, or did not answer. */
internal class Refused : Exception("The phone did not allow its screen to be shown.")

/**
 * The phone's screen, as Android lets this app take it. Since Android 14 each "yes" of the person
 * is good for one display only, so that display is kept, and only what it draws on changes: then
 * the question comes once for as long as the computer stays, not once for each window.
 */
internal class Projection(private val projection: MediaProjection, private val context: Context, ended: () -> Unit) {
    private var display: VirtualDisplay? = null
    private var over = false
    private val gone = CompletableDeferred<Unit>()

    init {
        // Android asks for this before the display is made.
        projection.registerCallback(
            object : MediaProjection.Callback() {
                override fun onStop() {
                    finish()
                    ended()
                    gone.complete(Unit)
                }
            },
            Handler(Looper.getMainLooper()),
        )
    }

    /** The display goes with the projection. Touching it afterwards throws. */
    @Synchronized
    private fun finish() {
        over = true
        display?.release()
        display = null
    }

    /** Draws the screen on [surface], in this size. */
    @Synchronized
    fun show(surface: Surface, width: Int, height: Int) {
        check(!over) { "Android took the screen back" }
        val density = context.resources.displayMetrics.densityDpi
        val shown = display
        if (shown == null) {
            display = projection.createVirtualDisplay(
                "Orither", width, height, density, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, surface, null, null,
            )
        } else {
            shown.resize(width, height, density)
            shown.surface = surface
        }
    }

    /** Has the screen drawn once more though nothing on it changed. */
    @Synchronized
    fun redraw() {
        val shown = display ?: return
        val surface = shown.surface ?: return
        shown.surface = null
        shown.surface = surface
    }

    /** Draws on [surface] no longer, unless another took its place meanwhile. */
    @Synchronized
    fun hide(surface: Surface) {
        display?.takeIf { it.surface == surface }?.surface = null
    }

    fun stop() = projection.stop()

    /** Stops it, and returns once everybody knows. */
    suspend fun end() {
        stop()
        withTimeoutOrNull(BACK_WITHIN_MS) { gone.await() }
    }
}

/** The one [Projection] there is, and the question that leads to it. */
internal object Projections {
    private val asking = Mutex()

    @Volatile
    private var held: Projection? = null

    @Volatile
    private var answer: CompletableDeferred<Projection>? = null

    /** Called when Android or the person takes the screen back. */
    var onEnded: () -> Unit = {}

    val current: Projection? get() = held

    /**
     * The screen: at once while it is held, and after the person's "yes" otherwise. [ask] puts the
     * question on the phone, and [unask] takes it away once nobody waits for the answer. Throws [Refused].
     */
    suspend fun get(ask: () -> Unit, unask: () -> Unit): Projection = asking.withLock {
        held?.let { return it }
        val answer = CompletableDeferred<Projection>().also { answer = it }
        try {
            ask()
            withTimeoutOrNull(ANSWER_WITHIN_MS) { answer.await() } ?: throw Refused()
        } finally {
            this.answer = null
            unask()
        }
    }

    fun allowed(context: Context, projection: MediaProjection) {
        val given = Projection(projection, context) {
            held = null
            onEnded()
        }
        held = given
        // Nobody waits any more: the window was closed before the answer.
        if (answer?.complete(given) != true) given.stop()
    }

    fun refused() {
        answer?.completeExceptionally(Refused())
    }

    /** Gives the screen back to Android, whoever has it. */
    fun release() {
        held?.stop()
    }

    /** Gives it back if it is [unused]. Whoever asks for it meanwhile waits, and gets a new one. */
    suspend fun giveBack(unused: () -> Boolean) = asking.withLock {
        if (unused()) withContext(NonCancellable) { held?.end() }
    }
}
