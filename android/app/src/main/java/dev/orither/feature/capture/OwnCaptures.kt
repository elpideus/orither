package dev.orither.feature.capture

import android.app.NotificationManager
import android.content.Context
import android.os.ParcelFileDescriptor
import android.util.Log
import dev.orither.R
import dev.orither.feature.access.Switches
import dev.orither.feature.access.What
import dev.orither.feature.body
import dev.orither.feature.bringForward
import dev.orither.feature.cancelApart
import dev.orither.feature.hardware.used
import dev.orither.link.Link
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val NOTIFICATION = 13

/** What the names of these captures start with, unlike the engine's. */
private const val OWN = "app-"

/** How long a computer that went away may take to come back before Android's question comes again. */
private const val KEEP_FOR_MS = 60_000L

/** The captures this app makes itself, for a phone without the engine. Which of them run is in [captures]. */
internal class OwnCaptures(
    private val context: Context,
    private val switches: Switches,
    private val captures: Captures,
    /** Whether Android gives the screen without asking, so that nothing is gained by keeping it. */
    private val screenIsFree: () -> Boolean,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val running = ConcurrentHashMap<String, OwnCapture>()
    private var leaving: Job? = null

    init {
        Projections.onEnded = {
            CaptureService.stop(context)
            running.values.filterIsInstance<ScreenCapture>().filter { it.begun }.forEach { it.close() }
        }
        scope.launch { captures.now.collect { holdHardware() } }
        scope.launch { captures.now.collect { rest() } }
    }

    private fun own() = captures.now.value.filterKeys(::made).values

    /**
     * Lends the microphone or the camera, with scrcpy's options, until it is cancelled or ends by
     * itself. Throws, in words for the person at the computer, when Android keeps them from Orither.
     */
    suspend fun lend(name: String, what: What, options: List<String>, begun: () -> Unit) {
        val ended = CompletableDeferred<Unit>()
        val end = { ended.complete(Unit); Unit }
        val capture = if (what == What.CAMERA) Camera(context, values(options), end) else Microphone(end)
        running[name] = capture
        try {
            val called = if (what == What.CAMERA) "camera" else "microphone"
            check(holdHardware()) { "Android keeps the $called from Orither while it is not open on your phone. Open Orither there and try again." }
            if (capture is Camera) capture.start() else (capture as Microphone).start()
            begun()
            ended.await()
        } catch (failure: Exception) {
            if (failure !is CancellationException) Log.w("Orither", "no $what for the computer: $failure")
            throw failure
        } finally {
            running.remove(name)
            capture.close()
        }
    }

    private suspend fun holdHardware() = HardwareService.hold(context) { used(own()) }

    private fun values(options: List<String>) = options.associate { it.substringBefore('=') to it.substringAfter('=') }

    /**
     * Shows the phone's screen, with scrcpy's options, until it is cancelled or ends by itself. The
     * person may have to allow it first: [peer] hears how that goes.
     */
    suspend fun show(name: String, options: List<String>, peer: String, begun: () -> Unit) = coroutineScope {
        val ended = CompletableDeferred<Unit>()
        val capture = ScreenCapture(context, switches, values(options)) { ended.complete(Unit) }
        running[name] = capture
        try {
            begun()
            val asking = launch { begin(name, capture, peer) }
            ended.await()
            asking.cancel()
        } finally {
            running.remove(name)
            capture.close()
        }
    }

    private suspend fun begin(session: String, capture: ScreenCapture, peer: String) {
        try {
            val asks = Projections.current == null
            if (asks && !screenIsFree()) tell(peer, "asking", session)
            val projection = Projections.get({ ask(peer) }, ::unask)
            if (asks) tell(peer, "allowed", session)
            capture.start(projection)
        } catch (closed: CancellationException) {
            // The window went before the answer came.
            throw closed
        } catch (failure: Exception) {
            Log.w("Orither", "no screen for the computer: ${failure.message}")
            tell(peer, "refused", session)
            capture.close()
        }
    }

    fun attach(name: String, channel: Int): ParcelFileDescriptor = (running[name] ?: error("no capture $name")).attach(channel)

    fun disconnected() = rest()

    /**
     * Nothing shows the screen any more. It goes back to Android at once if that costs nothing,
     * and otherwise once no computer is there to open another window.
     */
    @Synchronized
    private fun rest() {
        leaving?.cancel()
        val unused = { own().none { it.what == What.SCREEN } }
        if (!unused() || Projections.current == null) return
        val keepFor = if (screenIsFree()) 0 else if (Link.peers.value.none { it.online }) KEEP_FOR_MS else return
        leaving = scope.launch {
            delay(keepFor)
            Projections.giveBack(unused)
        }
    }

    private fun ask(peer: String) {
        val computer = Link.peers.value.find { it.id == peer }?.device?.name.orEmpty()
        bringForward(
            context,
            AskScreenActivity.intent(context, asks = !screenIsFree()),
            NOTIFICATION,
            context.getString(R.string.capture_asked, computer),
            context.getString(R.string.capture_asked_about),
        )
    }

    private fun unask() {
        context.getSystemService(NotificationManager::class.java).cancelApart(NOTIFICATION)
        AskScreenActivity.dismiss()
    }

    private fun tell(peer: String, what: String, session: String) {
        runCatching { Link.notify(peer, "screen", what, body(mapOf("session" to session))) }
    }

    companion object {
        /** A name for a capture by this app. */
        fun new() = "$OWN${UUID.randomUUID()}"

        /** Whether [name] is one of these, though it may be over by now, and not the engine's. */
        fun made(name: String) = name.startsWith(OWN)
    }
}
