package dev.orither.feature.monitor

import android.os.ParcelFileDescriptor
import android.view.Surface
import android.view.SurfaceHolder
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.orither.link.Link
import kotlin.concurrent.thread
import kotlin.random.Random
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put

/** One of the computer's monitors, as it described it. */
data class ComputerScreen(val name: String?, val width: Int, val height: Int)

/**
 * One computer's screens on this phone, through its `screens` feature: which there are, which
 * one shows, and its pictures on a surface. Only one screen streams at a time; picking another
 * stops this one's video, moves the computer's pointer onto the new one and streams that.
 * Everything here runs on the main thread, apart from the decoder's own.
 */
class ScreenViewer(private val peer: String) : SurfaceHolder.Callback {
    var screens by mutableStateOf<List<ComputerScreen>>(emptyList())
        private set

    var shown by mutableIntStateOf(0)
        private set

    /** The shown screen's width and height, from the computer, then from its pictures. */
    var size by mutableStateOf<Pair<Int, Int>?>(null)
        private set

    /** Whether the computer has not answered yet: it may be asking its user, and takes no input from this phone then. */
    var waiting by mutableStateOf(true)
        private set

    /** Whether pictures are coming. */
    var playing by mutableStateOf(false)
        private set

    /** What went wrong, in the computer's words or ours. A touch tries again. */
    var problem by mutableStateOf<String?>(null)
        private set

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var session: Long? = null
    private var surface: Surface? = null
    private var starting: Job? = null
    private var decoder: MonitorDecoder? = null
    private var decoding: Thread? = null

    private var opening: Job? = null

    /** What the last question for the screens is called, by which it is taken back before it has a session. */
    private var request = 0L

    /** Ends the session once nobody has looked for a while. */
    private var leaving: Job? = null
    private var left = false

    /** Times in a row the pictures were started again by themselves, since the last that came. */
    private var resumes = 0

    init {
        current = this
    }

    /**
     * Asks the computer for its screens and shows the first, or the one shown before. Asking
     * again gets the same session back while the computer keeps it, or a new one.
     */
    fun open() {
        val first = session == null
        waiting = first
        problem = null
        request = Random.nextLong(1, 1L shl 53)
        val question = buildJsonObject { put("request", request) }
        opening = scope.launch {
            runCatching { Link.call(peer, ID, "open", question) as JsonObject }
                .onSuccess { answer ->
                    session = answer["session"]!!.jsonPrimitive.long
                    // The person at the computer took longer to allow it than anybody waited here.
                    if (left) return@launch end()
                    screens = answer["screens"]!!.jsonArray.map {
                        val screen = it.jsonObject
                        ComputerScreen(
                            screen["name"]?.jsonPrimitive?.takeIf { name -> name.isString }?.content,
                            screen["width"]?.jsonPrimitive?.intOrNull ?: 16,
                            screen["height"]?.jsonPrimitive?.intOrNull ?: 9,
                        )
                    }
                    if (shown >= screens.size) shown = 0
                    play(shown, point = first)
                }
                .onFailure { if (first) problem = it.message ?: it.toString() else failed(it.message ?: it.toString()) }
            waiting = false
        }
    }

    /** The person looks at it, for the first time or again. */
    fun seen() {
        leaving?.cancel()
        left = false
        // After a no at the computer only a touch asks again.
        if (session == null && problem == null && opening?.isActive != true) open()
    }

    /** The phone shows something else. A look at another app is no end, but a computer is not to share its screens with nobody for long. */
    fun unseen() {
        leaving = scope.launch {
            delay(KEPT_UNSEEN_MS)
            left = true
            end()
        }
    }

    /** Shows screen [index], from 0, with the computer's pointer in its middle. */
    fun show(index: Int) {
        if (index == shown && playing) return
        shown = index
        play(index, point = true)
    }

    /** After a problem: opens again what it can. */
    fun retry() {
        if (waiting) return
        resumes = 0
        open()
    }

    private fun play(index: Int, point: Boolean) {
        val session = session ?: return
        val surface = surface ?: return
        problem = null
        starting?.cancel()
        starting = scope.launch {
            stopDecoder()
            val body = buildJsonObject {
                put("session", session)
                put("screen", index)
            }
            if (point) runCatching { Link.notify(peer, ID, "point", body) }
            screens.getOrNull(index)?.let { size = it.width to it.height }
            val video = runCatching { Link.open(peer, ID, "video", body).receiveVideo() }
                .getOrElse {
                    ensureActive()
                    failed(it.message ?: it.toString())
                    return@launch
                }
            // Another screen was picked meanwhile.
            runCatching { ensureActive() }.onFailure {
                video.close()
                return@launch
            }
            val decoder = MonitorDecoder(surface, ParcelFileDescriptor.AutoCloseInputStream(video)) { width, height ->
                scope.launch {
                    size = width to height
                    resumes = 0
                }
            }
            this@ScreenViewer.decoder = decoder
            playing = true
            decoding = thread(name = "screen video", isDaemon = true) {
                val decoded = decoder.run()
                scope.launch {
                    if (this@ScreenViewer.decoder === decoder) {
                        this@ScreenViewer.decoder = null
                        playing = false
                        // It ended by itself: the link moved to or from a cable, went away for a
                        // moment, or the computer stopped sharing.
                        if (decoded) failed(STOPPED) else gaveUp(UNSHOWN)
                    }
                }
            }
        }
    }

    /** The computer says the pictures cannot start, and why: trying again by itself would not help. */
    fun refused(from: String, about: Long, why: String) {
        scope.launch {
            if (from == peer && about == session) gaveUp(why)
        }
    }

    /** The pictures do not start again by themselves. */
    private fun gaveUp(why: String) {
        resumes = MOST_RESUMES
        problem = why
    }

    /**
     * Starts the pictures again a few times, as the link comes back within a second or two when
     * it changes route, before saying [why] they stopped.
     */
    private fun failed(why: String) {
        if (resumes >= MOST_RESUMES) {
            // The computer may have said better why.
            if (problem == null) problem = why
            return
        }
        resumes++
        scope.launch {
            delay(RESUME_AFTER_MS)
            if (problem == null && decoder == null && starting?.isActive != true) open()
        }
    }

    /** Stops the pictures, and waits until the decoder let go of the surface. */
    private suspend fun stopDecoder() {
        val decoder = decoder ?: return
        val decoding = decoding
        this.decoder = null
        this.decoding = null
        playing = false
        decoder.stop()
        withContext(Dispatchers.IO) { decoding?.join(DECODER_STOPS_WITHIN_MS) }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        surface = holder.surface
        play(shown, point = false)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        starting?.cancel()
        decoder?.stop()
        decoding?.join(DECODER_STOPS_WITHIN_MS)
        decoder = null
        decoding = null
        playing = false
        surface = null
    }

    /** Ends the session: the computer stops sharing its screens, or asking whether it may. */
    fun close() {
        if (current === this) current = null
        decoder?.stop()
        if (opening?.isActive == true) runCatching { Link.notify(peer, ID, "close", buildJsonObject { put("request", request) }) }
        end()
        scope.cancel()
    }

    private fun end() {
        session?.let { session -> runCatching { Link.notify(peer, ID, "close", buildJsonObject { put("session", session) }) } }
        session = null
    }

    companion object {
        const val ID = "screens"

        /** The viewer on screen, which the computer's word about its pictures goes to. */
        @Volatile var current: ScreenViewer? = null
        private const val STOPPED = "The picture stopped."
        private const val UNSHOWN = "This phone couldn't show the picture."
        private const val DECODER_STOPS_WITHIN_MS = 1_000L
        private const val MOST_RESUMES = 5
        private const val RESUME_AFTER_MS = 800L

        /** As long as the computer keeps them shared for a phone whose link dropped. */
        private const val KEPT_UNSEEN_MS = 30_000L
    }
}
