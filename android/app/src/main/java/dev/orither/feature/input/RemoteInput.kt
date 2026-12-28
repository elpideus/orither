package dev.orither.feature.input

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.orither.link.Link
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.floatOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * Motion summed over a frame and cut to tenths of a pixel. What is cut off stays
 * for the next frame, so slow motion adds up instead of getting lost.
 */
class Coalesced {
    private var x = 0f
    private var y = 0f

    fun add(dx: Float, dy: Float) {
        x += dx
        y += dy
    }

    /** The whole tenths gathered so far, or null when there are none yet. */
    fun take(): Pair<Float, Float>? {
        val tenthsX = (x * TENTHS).roundToInt()
        val tenthsY = (y * TENTHS).roundToInt()
        if (tenthsX == 0 && tenthsY == 0) return null
        val takenX = tenthsX / TENTHS
        val takenY = tenthsY / TENTHS
        x -= takenX
        y -= takenY
        return takenX to takenY
    }

    private companion object {
        const val TENTHS = 10f
    }
}

/** The way to a computer's `input` feature: [OverLink], but for a stage, which has no computer. */
interface InputWay {
    suspend fun ask(method: String, body: JsonObject): JsonElement
    fun tell(method: String, body: JsonObject)
}

/** The way to the computer [peer] itself. */
class OverLink(private val peer: String) : InputWay {
    override suspend fun ask(method: String, body: JsonObject) = Link.call(peer, FEATURE, method, body)
    override fun tell(method: String, body: JsonObject) = Link.notify(peer, FEATURE, method, body)

    private companion object {
        const val FEATURE = "input"
    }
}

/**
 * This phone as a computer's trackpad and keyboard, by [way] of the computer's `input`
 * feature. Everything goes out as a notice, in order, from the main thread. Motion
 * and scrolling go once a frame, and anything else first sends what motion is due.
 *
 * Ctrl, Shift, Alt and Super are held as long as a finger holds them ([hold], [letGo], see
 * [Held]). A quick tap of Ctrl, Shift or Alt arms it instead, as Shift is on a phone keyboard,
 * and the next key or text goes out with it held.
 */
class RemoteInput(private val way: InputWay, private val onClick: () -> Unit = {}) : TrackpadOutput, Typist {
    /** Whether the computer takes input. */
    var ready by mutableStateOf(false)
        private set

    /** What the user has to do before it does, in the computer's words. */
    var problem by mutableStateOf<String?>(null)
        private set

    var armed by mutableStateOf(emptySet<String>())
        private set

    /** The keys a finger holds now. */
    var holding by mutableStateOf(emptySet<String>())
        private set

    /** Whether the computer runs Windows, where the Super key has another name. */
    var onWindows by mutableStateOf(false)
        private set

    /** How much one of the computer's zoom steps zooms, as it says. */
    override var zoomStep = 1.2f
        private set

    /** Whether the computer zooms smoothly with `pinch`, as KDE does when it can. */
    override var zoomsSmoothly = false
        private set

    /** The pinch's latest ratio, sent once a frame as motion is. */
    private var pinchRatio: Float? = null

    /**
     * Runs when the computer's text cursor may have moved away from what was typed: after a
     * click, a key that moves it, or a shortcut. The keyboard then forgets its word.
     */
    var onElsewhere: () -> Unit = {}

    private val held = Held(::key) { tapped -> armed = if (tapped in armed) armed - tapped else armed + tapped }

    private val main = Handler(Looper.getMainLooper())
    private val motion = Coalesced()
    private val scrolling = Coalesced()
    private var due = false
    private val sendDue = Runnable { sendMotion() }

    /** Has the computer take input, after asking the user there if [ask], then keeps checking for as long as it runs. */
    suspend fun stayOpen(ask: Boolean = true) {
        open(ask)
        while (true) {
            delay(CHECK_EVERY_MS)
            open(ask = false)
        }
    }

    /** With [ask] false the computer only says how things stand, and asks the user nothing. */
    suspend fun open(ask: Boolean) {
        val answer = runCatching { way.ask("open", buildJsonObject { put("ask", ask) }) }
        val said = answer.getOrNull()?.jsonObject
        ready = said?.get("ready")?.jsonPrimitive?.booleanOrNull == true
        said?.get("os")?.jsonPrimitive?.contentOrNull?.let { onWindows = it == "windows" }
        said?.get("zoomStep")?.jsonPrimitive?.floatOrNull?.let { zoomStep = it }
        said?.get("pinch")?.jsonPrimitive?.booleanOrNull?.let { zoomsSmoothly = it }
        problem = answer.exceptionOrNull()?.let { it.message ?: it.toString() }
    }

    /** A finger went down on one of the phone's Ctrl, Shift, Alt or Super keys. */
    fun hold(modifier: String) {
        sendMotion()
        held.press(modifier, SystemClock.uptimeMillis())
        holding = held.keys
    }

    fun letGo(modifier: String) {
        sendMotion()
        held.release(modifier, SystemClock.uptimeMillis())
        holding = held.keys
    }

    /** Lets go of every key held, as the trackpad goes away, and ends any zooming. */
    fun releaseKeys() {
        if (zoomsSmoothly) pinchEnded(done = true)
        held.releaseAll()
        holding = held.keys
        armed = emptySet()
    }

    override fun move(dx: Float, dy: Float) {
        held.flush()
        motion.add(dx, dy)
        soon()
    }

    override fun scroll(dx: Float, dy: Float) {
        held.flush()
        scrolling.add(dx, dy)
        soon()
    }

    override fun pinch(ratio: Float) {
        pinchRatio = ratio
        soon()
    }

    override fun pinchReady() {
        send("pinch", buildJsonObject { put("ready", true) })
    }

    override fun pinchEnded(done: Boolean) {
        sendMotion()
        send("pinch", buildJsonObject {
            put("end", true)
            put("done", done)
        })
    }

    /** Zooms the computer's screen in by [steps], or out for fewer than none. */
    override fun zoom(steps: Int) {
        if (steps == 0) return
        sendMotion()
        send("zoom", buildJsonObject { put("steps", steps) })
    }

    override fun scrollEnded() {
        sendMotion()
        send("scroll", buildJsonObject {
            put("dx", 0)
            put("dy", 0)
            put("end", true)
        })
    }

    override fun click(button: String) {
        sendMotion()
        held.flush()
        onClick()
        send("click", buildJsonObject { put("button", button) })
        onElsewhere()
    }

    override fun button(button: String, down: Boolean) {
        sendMotion()
        held.flush()
        if (down) onClick()
        send("button", buildJsonObject {
            put("button", button)
            put("down", down)
        })
        if (!down) onElsewhere()
    }

    /** With nothing but Shift, letters are capitals, and those the computer types as they are. */
    override fun type(text: String) {
        val capitals = armed + held.keys == setOf(SHIFT)
        if (capitals) armed = emptySet()
        withArmed { send("text", buildJsonObject { put("text", if (capitals) text.uppercase() else text) }) }
        if (capitals) onElsewhere()
    }

    override fun press(key: String) {
        withArmed { key(key) }
        if (key in MOVES_THE_CURSOR) onElsewhere()
    }

    override fun erase(count: Int) {
        sendMotion()
        held.flush()
        repeat(count) { key("Backspace") }
    }

    private fun key(name: String, down: Boolean? = null) = send("key", buildJsonObject {
        put("key", name)
        down?.let { put("down", it) }
    })

    /**
     * Holds the armed modifiers around [action], and disarms them, after putting down those a
     * finger holds. A modifier a finger holds is down already and stays so.
     */
    private fun withArmed(action: () -> Unit) {
        sendMotion()
        held.flush()
        val extra = armed.filterNot(held::isDown)
        val shortcut = armed.isNotEmpty() || held.keys.isNotEmpty()
        armed = emptySet()
        extra.forEach { key(it, down = true) }
        action()
        extra.forEach { key(it, down = false) }
        if (shortcut) onElsewhere()
    }

    private fun soon() {
        if (due) return
        due = true
        main.postDelayed(sendDue, FRAME_MS)
    }

    private fun sendMotion() {
        main.removeCallbacks(sendDue)
        due = false
        motion.take()?.let { (dx, dy) -> send("move", delta(dx, dy)) }
        scrolling.take()?.let { (dx, dy) -> send("scroll", delta(dx, dy)) }
        pinchRatio?.let { ratio ->
            pinchRatio = null
            send("pinch", buildJsonObject { put("scale", ratio) })
        }
    }

    private fun delta(dx: Float, dy: Float) = buildJsonObject {
        put("dx", dx)
        put("dy", dy)
    }

    /** A computer that went away misses this, which is all that can happen to it. */
    private fun send(method: String, body: JsonObject) {
        runCatching { way.tell(method, body) }
    }

    companion object {
        const val CONTROL = "Control"
        const val SHIFT = "Shift"
        const val ALT = "Alt"
        const val META = "Meta"

        /** Keys after which the computer's text cursor is somewhere the keyboard knows nothing of. */
        private val MOVES_THE_CURSOR = setOf(
            "Enter", "Tab", "Escape", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown",
        )
        private const val FRAME_MS = 8L
        private const val CHECK_EVERY_MS = 2_000L
    }
}
