package dev.orither.feature.screen

import android.content.Context
import android.widget.Toast
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.engine.EngineGone
import dev.orither.engine.newCapture
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.access.By
import dev.orither.feature.access.State
import dev.orither.feature.access.Switches
import dev.orither.feature.access.What
import dev.orither.feature.access.captured
import dev.orither.feature.access.inUse
import dev.orither.feature.capture.Captures
import dev.orither.feature.capture.OwnCaptures
import dev.orither.feature.capture.guarded
import dev.orither.feature.hardware.HARDWARE
import dev.orither.feature.hardware.Hardware
import dev.orither.feature.hardware.Lender
import dev.orither.feature.hardware.NAMED
import dev.orither.feature.hardware.Stop
import dev.orither.feature.hardware.used
import dev.orither.feature.number
import dev.orither.feature.text
import dev.orither.link.Connection
import dev.orither.link.Link
import dev.orither.link.LinkStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/** How long an app may take to come onto the window that was opened for it. */
private const val MOVES_WITHIN_MS = 10_000L
private const val LOOK_EVERY_MS = 200L

/** Screen, audio and camera capture, from the engine while it runs and else by the app itself. */
internal class Screen(
    private val context: Context,
    private val engine: EngineClient,
    private val switches: Switches,
    private val hardware: Hardware,
) : Feature, Lender {
    override val id = "screen"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val captures = Captures(scope, ::taken)
    private val own = OwnCaptures(context, switches, captures) { Features.works.now.value[What.SCREEN].state == State.READY }

    init {
        hardware.follow(this)
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        "start" -> {
            val options = body.jsonObject.getValue("options").jsonArray.map { it.jsonPrimitive.content }
            val channels = body.jsonObject.getValue("channels").jsonPrimitive.int
            val what = captured(body)
            if (what in HARDWARE) hardware.check(peer, what)
            val works = Features.works.look()[what]
            HandoffTile.used(context, peer)
            val byApp = works.by == By.APP
            if (!byApp && works.state == State.OFF) error(Features.works.why(what, DOING.getValue(what)))
            val session = if (byApp) OwnCaptures.new() else newCapture()
            val capture = captures.add(session, what, peer, Connection.job(), replaces = { it.givesWayTo(what, peer, byApp) }, app = body.jsonObject["app"]?.jsonPrimitive?.contentOrNull) { begun ->
                when {
                    !byApp -> engine.capture(session, options, channels, begun)
                    what == What.SCREEN -> own.show(session, options, peer, begun)
                    else -> own.lend(session, what, options, begun)
                }
            }
            val begun = runCatching { capture.begin() }
            // The person may have stopped it while it started.
            if (what in HARDWARE) runCatching { hardware.check(peer, what) }.onFailure { end(session) }.getOrThrow()
            begun.getOrThrow()
            if (capture.app != null) scope.launch { bring(capture.app, session, peer) }
            JsonPrimitive(session)
        }
        "stop" -> {
            captures.now.value[body.text("session")]?.takeIf { it.peer == peer }?.end()
            JsonPrimitive(true)
        }
        "foreground" -> front()
        "touch" -> touch()
        // This app's scrcpy server takes a new bit rate while it captures, see android/scrcpy.
        "move" -> {
            val session = body.text("session")
            check(captures.now.value[session]?.peer == peer) { "no capture $session for this computer" }
            engine.move(session, body.number("task"))
            JsonPrimitive(true)
        }
        else -> super.call(method, body, peer)
    }

    /** Whether a computer's clicks reach the phone. */
    private suspend fun touch(): JsonElement {
        val works = Features.works.now.value[What.TOUCH]
        if (works.by == By.ENGINE) return Json.parseToJsonElement(engine.touch().toString())
        return buildJsonObject { put("refused", works.state != State.READY) }
    }

    /**
     * Whether this one ends for [what], which [peer] asked for since. A camera films for one at a time,
     * so the newest computer has it, and so it is with the screen Android lends the app. A
     * computer that asks for the microphone again has lost the one it had.
     */
    private fun Captures.Capture.givesWayTo(what: What, peer: String, byApp: Boolean) = this.what == what && when (what) {
        What.CAMERA -> true
        What.MICROPHONE -> this.peer == peer
        else -> byApp
    }

    /**
     * Android has an app in one place at a time, so the window [session] that opens for [app] takes
     * it out of another computer's, which would go on showing its last picture. That one ends once
     * the app has moved, and not before: its display takes along whatever is still on it.
     */
    private suspend fun bring(app: String, session: String, peer: String) {
        val others = captures.now.value.filterValues { it.app == app && it.peer != peer }.keys
        if (others.isEmpty()) return
        withTimeoutOrNull(MOVES_WITHIN_MS) {
            while (!engine.shows(session, app)) delay(LOOK_EVERY_MS)
        } ?: return
        others.filterNot { runCatching { engine.shows(it, app) }.getOrDefault(false) }.forEach(captures::leave)
    }

    /** Another computer took what this one was for, whose computer hears it before it ends. */
    private fun taken(session: String, capture: Captures.Capture) {
        if (capture.what in HARDWARE) return hardware.taken(session, Stop(capture.peer, capture.what))
        runCatching { Link.notify(capture.peer, id, "taken", buildJsonObject { put("session", session) }) }
    }

    /**
     * The app the user has in front, for a computer to take over after the user
     * asked for that here. Null when there is none, which the phone says itself.
     */
    private suspend fun front(): JsonElement {
        runCatching { engine.collapseShade() }
        val app = try {
            engine.foreground()
        } catch (_: EngineGone) {
            error(Features.works.why(What.HANDOFF, "send the app you are using to your computer"))
        }
        if (app == null) {
            withContext(Dispatchers.Main) { Toast.makeText(context, R.string.handoff_nothing, Toast.LENGTH_SHORT).show() }
            return JsonNull
        }
        val packages = context.packageManager
        val label = runCatching { packages.getApplicationLabel(packages.getApplicationInfo(app.packageName, 0)) }
        return buildJsonObject {
            put("task", app.task)
            put("package", app.packageName)
            put("label", label.getOrNull()?.toString() ?: app.packageName)
        }
    }

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        val session = body.jsonObject.getValue("session").jsonPrimitive.content
        val channel = body.jsonObject.getValue("channel").jsonPrimitive.int
        val paced = body.jsonObject["paced"]?.jsonPrimitive?.booleanOrNull == true
        val capture = captures.now.value[session]?.takeIf { it.peer == peer } ?: error("no capture $session for this computer")
        val (isOwn, what) = OwnCaptures.made(session) to capture.what
        val steers = channel == STEERING && what !in HARDWARE
        val socket = if (isOwn) own.attach(session, channel) else engine.attach(session, channel)
        when {
            steers -> return stream.attach(if (isOwn) socket else guarded(socket, switches))
            paced -> stream.attachVideo(socket, camera = what == What.CAMERA)
            else -> stream.attachCapture(socket, peer)
        }
        capture.takenWhile(stream::isOpen)
        inUse.add(what, peer, stream::isOpen) { if (what in HARDWARE) hardware.stop(setOf(Stop(peer, what))) else capture.end() }
    }

    override val lent: Map<String, Stop>
        get() = captures.now.value.filterValues { it.what in NAMED }.mapValues { Stop(it.value.peer, it.value.what) }

    override val byEngine get() = captures.now.map { all -> used(all.filterKeys { !OwnCaptures.made(it) }.values, NAMED) }

    override fun end(session: String) {
        captures.now.value[session]?.let { ending -> captures.end { it === ending } }
    }

    override fun disconnected(peer: String) = own.disconnected()

    override fun turnedOff(what: What) = captures.end { it.what == what }

    private companion object {
        /** The channel a window's touches and keys come on. */
        const val STEERING = 1
        val DOING = mapOf(
            What.SCREEN to "show its screen",
            What.APP_WINDOWS to "open an app in a window of its own",
            What.CAMERA to "lend its camera",
            What.MICROPHONE to "lend its microphone",
        )
    }
}
