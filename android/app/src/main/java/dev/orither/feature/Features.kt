package dev.orither.feature

import android.app.NotificationManager
import android.content.Context
import dev.orither.engine.EngineClient
import dev.orither.engine.EngineGone
import dev.orither.feature.access.Streams
import dev.orither.feature.access.Switches
import dev.orither.feature.access.What
import dev.orither.feature.access.Works
import dev.orither.feature.access.uses
import dev.orither.feature.apps.Apps
import dev.orither.feature.calls.Calls
import dev.orither.feature.clipboard.Clipboard
import dev.orither.feature.devices.Devices
import dev.orither.feature.files.ArrivalNotice
import dev.orither.feature.files.Arrivals
import dev.orither.feature.files.Files
import dev.orither.feature.files.HalvesOnDisk
import dev.orither.feature.gallery.Gallery
import dev.orither.feature.hardware.Hardware
import dev.orither.feature.hardware.Speaker
import dev.orither.feature.helper.Helper
import dev.orither.feature.monitor.Monitor
import dev.orither.feature.nearby.Nearby
import dev.orither.feature.notifications.Notifications
import dev.orither.feature.screen.Screen
import dev.orither.feature.sms.Messages
import dev.orither.feature.system.About
import dev.orither.feature.update.Update
import dev.orither.feature.whatsapp.WhatsApp
import dev.orither.link.LinkStream
import dev.orither.link.Peer
import kotlinx.serialization.json.JsonElement
import dev.orither.feature.input.OutOfReach

/** Every feature of the app, and the routing of messages to them. */
object Features {
    private var installed: Map<String, Feature> = emptyMap()
    private val streams = Streams(LinkStream::isOpen, LinkStream::close)

    /** What the person turned off, checked here before anything runs for a computer, and before the phone tells one anything. */
    internal lateinit var switches: Switches
        private set

    lateinit var engine: EngineClient
        private set

    /** Starts the engine through a computer, watches it, and says why it stopped. */
    internal lateinit var helper: Helper
        private set

    /** The clipboard that the phone and its computers share. */
    internal lateinit var clipboard: Clipboard
        private set

    /** The files that computers send, for as long as they are on their way. */
    internal lateinit var arrivals: Arrivals
        private set

    /** The person's say over the microphone and the camera. */
    internal lateinit var hardware: Hardware
        private set

    /** What works on this phone, and what is missing. */
    internal lateinit var works: Works
        private set

    /** Everything the user may want to allow, in the order to show it. */
    val access: List<Access> get() = installed.values.mapNotNull { it.access }

    fun install(context: Context) {
        context.getSystemService(NotificationManager::class.java).cancelLeftBehind()
        switches = Switches(context.getSharedPreferences("switches", Context.MODE_PRIVATE))
        engine = EngineClient(context)
        val halves = HalvesOnDisk(context)
        arrivals = Arrivals(ArrivalNotice(context))
        installed = listOf(
            Echo(),
            Notifications(context, engine),
            Messages(context, engine),
            Calls(context, engine),
            WhatsApp(context, engine),
            Gallery(context),
            Files(context, halves, arrivals),
            Clipboard(context, engine, halves, arrivals).also { clipboard = it },
            Nearby(context, engine),
            About(context),
            Devices(context),
            Apps(context, engine),
            Speaker(),
            Hardware(context).also { hardware = it },
            Screen(context, engine, switches, hardware),
            Helper(context, engine).also { helper = it },
            Works(context, helper, switches).also { works = it },
            Monitor(),
            OutOfReach(context),
            Update(context, engine),
        ).associateBy { it.id }
    }

    suspend fun call(feature: String, method: String, body: JsonElement, peer: String): JsonElement {
        switches.check(peer, feature, method, body)
        return try {
            find(feature).call(method, body, peer)
        } catch (gone: EngineGone) {
            throw IllegalStateException(helper.missing("do this"), gone)
        } catch (refused: SecurityException) {
            // Android's own words are for a programmer.
            val what = uses(feature, method, body).firstOrNull() ?: throw refused
            throw IllegalStateException(works.why(what, "do this"), refused)
        }
    }

    suspend fun notice(feature: String, method: String, body: JsonElement, peer: String) {
        switches.check(peer, feature, method, body)
        find(feature).notice(method, body, peer)
    }

    suspend fun stream(feature: String, method: String, body: JsonElement, stream: LinkStream, peer: String) {
        switches.check(peer, feature, method, body)
        streams.add(stream, peer, uses(feature, method, body))
        find(feature).stream(method, body, stream, peer)
    }

    /** Whether the person lets the phone tell [computer] this. */
    fun mayTell(computer: String, feature: String, method: String, body: JsonElement) = switches.allows(computer, feature, method, body)

    /** The person turned [what] off, so everything that serves only it ends now. */
    internal fun turnedOff(what: What) {
        streams.end(switches::offFor)
        installed.values.forEach { it.turnedOff(what) }
    }

    /** The person keeps the clipboard from [computer], so what it has of that ends now. */
    internal fun clipboardKeptFrom(computer: String) {
        streams.end(switches::offFor)
        clipboard.leave(computer)
    }

    fun connected(peer: Peer) = installed.values.forEach { it.connected(peer) }

    fun disconnected(peer: String) = installed.values.forEach { it.disconnected(peer) }

    fun unlinked(peer: String) = installed.values.forEach { it.unlinked(peer) }

    fun route(peer: String, route: String) = installed.values.forEach { it.route(peer, route) }

    fun allowed() = installed.values.forEach { it.allowed() }

    /** Whether a computer can start the engine again without a cable. */
    fun recovers() = helper.canReturn()

    private fun find(feature: String): Feature =
        installed[feature] ?: throw UnsupportedOperationException("unknown feature $feature")
}
