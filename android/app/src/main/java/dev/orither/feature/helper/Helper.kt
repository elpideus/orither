package dev.orither.feature.helper

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.database.ContentObserver
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.Access
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.body
import dev.orither.feature.flag
import dev.orither.feature.number
import dev.orither.link.Link
import dev.orither.link.LinkStream
import dev.orither.link.Peer
import java.net.InetAddress
import java.net.Socket
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

private const val TAG = "Orither"
private const val WIRELESS = "adb_wifi_enabled"
private const val BEFORE = "before"
private const val OPENED_AT = "opened-at"
private const val FAMILIAR = "familiar"

/** The phone's own adb ([OwnAdb]), as the owner of an open, beside the computers. */
private const val OWN = "own"

/** Android turns wireless debugging straight back off on a network the user has not trusted. */
private const val SETTLE_MS = 1_500L
private const val ANSWER_WITHIN_MS = 60_000L

/** A computer needs seconds. This is for one that went quiet before saying it was done. */
private const val OPEN_FOR_MS = 120_000L

/** An open this long ago can no longer be under way, so whatever the setting is now, the person made it. */
private const val STILL_OPEN_MS = OPEN_FOR_MS + 30_000L

/** Android's question can outlast the wait. The computer is told of an answer that comes this late. */
private const val LATE_ANSWER_MS = 300_000L
/**
 * How long after the person allowed something the phone waits before Android asks about the
 * network. They may still be tapping, and a tap that lands as Android's question appears goes to
 * the screen under it, which moves to the front and hides the question for good.
 */
private const val QUIET_BEFORE_ASKING_MS = 3_000L
private const val ASKING_CHANNEL = "asking"
private const val ASKING_NOTIFICATION = 9

/** Why the engine last stopped, for the computer to word: see [Why]. */
@Serializable
private data class StoppedBody(val why: String, val at: Long, val timeout: String, val keys: List<String>)

@Serializable
private data class Status(
    val running: Boolean,
    val launch: String,
    val model: String,
    val recovers: Boolean,
    /** This phone says when the engine dies, so the computer need not keep asking. */
    val watches: Boolean = true,
    val stopped: StoppedBody? = null,
)

@Serializable
private data class Opened(val state: String, val port: Int? = null)

/** What a computer's request to turn everything on left off, by name. */
@Serializable
private data class Allowed(val missing: List<String>)

/**
 * Lets a computer start the engine without a cable, which is what a restarted phone
 * needs. Only adb can start the engine, so the computer brings its own: this turns
 * on Android's wireless debugging for a moment and carries the computer's adb to it
 * through the link, on whatever network the two are. Android still checks the
 * computer's key, and asks the user once for each network.
 */
internal class Helper(private val context: Context, private val engine: EngineClient) : Feature {
    override val id = "helper"
    override val access = Access.Shell(
        R.string.access_restarts,
        R.string.access_restarts_about,
        R.drawable.ic_restart,
        Manifest.permission.WRITE_SECURE_SETTINGS,
    )
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val resolver = context.contentResolver
    private val services = AdbServices(context)
    private val memory = context.getSharedPreferences(id, Context.MODE_PRIVATE)
    private val lock = Mutex()
    private var owner: String? = null

    @Volatile private var port: Int? = null
    private var ending: Job? = null
    private var owning: Job? = null
    private var waitingLate: Job? = null
    private var asked: Job? = null

    /** Android's 7-day limit on computers' keys, which Orither turns off once it has told the person. */
    val limit = KeyLimit(context)

    /** The phone's own adb, once paired with its own Wireless debugging: it starts the engine with no computer. */
    val own = OwnAdb(context, engine, this)

    /** Watches the engine, starts it again with the phone's own adb, and tells the computers when that cannot. */
    val watch = Watch(context, engine, scope, restart = { own.start() }) { stopped ->
        if (stopped.why == Why.DEVELOPER_OPTIONS) limit.resetByAndroid()
        Link.broadcast(id, "lost", body(stopped.body()))
    }

    /**
     * Wireless debugging as it was before Orither turned it on, on disk in case Orither stops first.
     * Set only while the setting is Orither's doing: once anyone else changes it, it is theirs.
     */
    private var before: Int?
        get() = memory.getInt(BEFORE, -1).takeIf { it >= 0 }
        set(value) = memory.edit {
            if (value == null) remove(BEFORE).remove(OPENED_AT) else putInt(BEFORE, value).putLong(OPENED_AT, System.currentTimeMillis())
        }

    init {
        scope.launch {
            lock.withLock {
                // Orither stopped during an open, and this is the app starting again. Only an open that
                // could still be under way is Orither's to undo: anything older, the person has had since.
                val at = memory.getLong(OPENED_AT, 0)
                if (System.currentTimeMillis() - at in 0..STILL_OPEN_MS && wireless() == 1) close() else before = null
            }
        }
        watch.start()
        scope.launch { limit.apply() }
        scope.launch { watchSwitches() }
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        "status" -> body(status())
        "open" -> body(lock.withLock { open(body.flag("quiet"), peer) })
        "allow" -> body(allowAll())
        else -> super.call(method, body, peer)
    }

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        // Another computer's close is not this open's end.
        if (method == "close") lock.withLock { if (peer == owner) close() }
    }

    override fun connected(peer: Peer) = watch.kick()

    /** A computer asks this after it starts the engine, which is when the watch should see the new one. */
    private suspend fun status(): Status {
        val running = engine.isRunning()
        if (running) watch.kick()
        val stopped = watch.explained(if (running) runCatching { engine.debugging() }.getOrNull() else null)
        if (running) limit.apply()
        return Status(running, engine.launchCommand, Build.MODEL, access.isGranted(context), stopped = stopped?.body())
    }

    private fun Stopped.body() = StoppedBody(why.id, at, before.timeout, before.keys)

    /**
     * What a feature that needs the engine answers while it is not running, rather than seem to
     * work: [only] is what Android lets only the engine do.
     */
    fun missing(only: String): String {
        val next = when {
            global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED) == "0" ->
                "Developer options are off on your phone: turn them on again, with USB debugging."
            own.state.value.paired -> "Your phone is starting it again."
            access.isGranted(context) -> "Your computer is starting it again."
            else -> "Connect your phone to your computer with a USB cable once."
        }
        return "Orither's helper is not running on your phone, and only it can $only. $next"
    }

    /** Carries one adb connection, to the port opened for it and nowhere else. */
    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        val wanted = body.number("port")
        if (method != "connect" || wanted != port) return stream.close()
        val socket = withContext(Dispatchers.IO) { runCatching { Socket(InetAddress.getLoopbackAddress(), wanted) } }
            .getOrElse { return stream.close() }
        try {
            stream.attach(ParcelFileDescriptor.fromSocket(socket))
        } finally {
            socket.close()
        }
    }

    override fun disconnected(peer: String) {
        scope.launch { lock.withLock { if (peer == owner) close() } }
    }

    /**
     * Turns on everything the engine can, for a computer setting the phone up over USB, and says
     * what is still off afterwards. Reading each one again is what counts, not the commands' exit
     * codes, since some fail harmlessly on Android versions that lack them.
     */
    private suspend fun allowAll(): Allowed {
        check(engine.isRunning()) { "Orither's helper is not running on the phone" }
        val missing = Features.access.filterNot { it.isGranted(context) }
        if (missing.isNotEmpty()) runCatching { engine.grant(missing.flatMap { it.grants }) }
        Features.allowed()
        return Allowed(Features.access.filterNot { it.isGranted(context) }.map { context.getString(it.title) })
    }

    /** The user is looking at the phone, which is the moment for Android to ask about this network. */
    override fun allowed() {
        if (!access.isGranted(context) || wifi() in familiar()) return
        scope.launch {
            delay(QUIET_BEFORE_ASKING_MS)
            Link.broadcast(id, "ready")
        }
    }

    private suspend fun open(quiet: Boolean, peer: String): Opened {
        if (!access.isGranted(context)) return Opened("permission")
        // The person's way to keep debugging off, which Orither does not undo.
        if (global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED) == "0") return Opened("developer")
        val network = wifi() ?: return Opened("wifi")
        if (quiet && network !in familiar()) return Opened("unfamiliar")
        waitingLate?.cancelAndJoin()
        keepUsbDebugging()
        limit.apply()
        if (owner == null) before = wireless().takeIf { it != 1 }
        owner = peer
        if (!switchOn(quiet)) {
            // A quiet open that made Android ask was wrong about this network.
            if (quiet) remember(network, false)
            close()
            if (!quiet) waitingLate = scope.launch { waitForLateAnswer() }
            return Opened(if (quiet) "unfamiliar" else "denied")
        }
        if (before != null) ownUntilChanged()
        val found = discover() ?: return Opened("unreachable").also { close() }
        port = found
        remember(network, true)
        ending?.cancel()
        ending = scope.launch {
            delay(OPEN_FOR_MS)
            lock.withLock { close() }
        }
        return Opened("ready", found)
    }

    /**
     * Opens Wireless debugging for the phone's own adb as for a computer, with the same care for
     * the person's own setting, runs [use] with adbd's port, and puts the setting back. Fails with
     * [Unopened] when it cannot open now: no Wi-Fi, a network Orither has not seen it open on and
     * [quiet], Developer options off, or a computer in the middle of its own open.
     */
    suspend fun <T> withWireless(quiet: Boolean, use: suspend (port: Int) -> T): T {
        val opened = lock.withLock {
            // That computer is starting the engine already.
            if (owner != null && owner != OWN) throw Unopened("busy")
            open(quiet, OWN)
        }
        val port = opened.port ?: throw Unopened(opened.state)
        try {
            return use(port)
        } finally {
            lock.withLock { if (owner == OWN) close() }
        }
    }

    /** Why Wireless debugging could not be opened, as [open] names it. */
    class Unopened(val state: String) : Exception("Wireless debugging did not open: $state")

    /**
     * Wireless debugging alone keeps adbd running only while it is on, and adbd takes the engine
     * with it when it stops. So the engine outlives the moment Orither turns Wireless debugging
     * back off only with USB debugging on, and Orither keeps it on.
     */
    private fun keepUsbDebugging() {
        if (global(Settings.Global.ADB_ENABLED) == "1") return
        runCatching { Settings.Global.putInt(resolver, Settings.Global.ADB_ENABLED, 1) }
            .onFailure { Log.w(TAG, "USB debugging stays off: ${it.message}") }
    }

    /** Ends Orither's claim on the setting as soon as anyone else changes it, so it never undoes their change. */
    private fun ownUntilChanged() {
        owning?.cancel()
        owning = scope.launch {
            changes().first { wireless() != 1 }
            lock.withLock { before = null }
        }
    }

    /**
     * The person may answer Android's question after Orither stopped waiting. The setting is theirs
     * then, and stays as they left it, but the computers learn that they can start the engine now.
     */
    private suspend fun waitForLateAnswer() = withTimeoutOrNull(LATE_ANSWER_MS) {
        changes().first { wireless() == 1 }
        Link.broadcast(id, "retry")
    }

    /**
     * Turns wireless debugging on. On a network the user has not trusted, Android turns
     * it straight back off and asks them, then turns it on itself if they allow.
     */
    private suspend fun switchOn(quiet: Boolean): Boolean {
        Settings.Global.putInt(resolver, WIRELESS, 1)
        delay(SETTLE_MS)
        if (wireless() == 1) return true
        if (quiet) return false
        owner?.takeIf { it != OWN }?.let { Link.notify(it, id, "asking") }
        showAsking()
        return withTimeoutOrNull(ANSWER_WITHIN_MS) { changes().first { wireless() == 1 } } != null
    }

    /**
     * Android's question about the network can vanish before anyone sees it, as when a tap lands on
     * the screen under it the moment it appears, and Android does not ask again by itself. So the
     * phone says so in a notice of its own, which opens Wireless debugging: turning it on there asks
     * again. It goes once the person allows, or when the answer would come too late to matter.
     */
    private fun showAsking() {
        val notifications = context.getSystemService(NotificationManager::class.java)
        if (!notifications.areNotificationsEnabled()) return
        val channel = NotificationChannel(ASKING_CHANNEL, context.getString(R.string.asking_channel), NotificationManager.IMPORTANCE_HIGH)
        notifications.createNotificationChannel(channel)
        val settings = own.wirelessDebugging().addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val open = PendingIntent.getActivity(context, ASKING_NOTIFICATION, settings, PendingIntent.FLAG_IMMUTABLE)
        val text = context.getString(R.string.asking_text)
        val notice = Notification.Builder(context, ASKING_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.asking_title))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        if (runCatching { notifications.notify(ASKING_NOTIFICATION, notice) }.isFailure) return
        asked?.cancel()
        asked = scope.launch {
            withTimeoutOrNull(ANSWER_WITHIN_MS + LATE_ANSWER_MS) { changes().first { wireless() == 1 } }
            notifications.cancel(ASKING_NOTIFICATION)
        }
    }

    /** Puts wireless debugging back the way it was before Orither turned it on, if it is still Orither's doing. */
    private fun close() {
        ending?.cancel()
        owning?.cancel()
        port = null
        owner = null
        val restore = before ?: return
        if (wireless() == 1) runCatching { Settings.Global.putInt(resolver, WIRELESS, restore) }
        before = null
    }

    private fun wireless() = Settings.Global.getInt(resolver, WIRELESS, 0)

    private fun global(name: String) = runCatching { Settings.Global.getString(resolver, name) }.getOrNull().orEmpty()

    /** Each change to wireless debugging, starting with the current state. */
    private fun changes(vararg names: String = arrayOf(WIRELESS)): Flow<Unit> = callbackFlow {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                trySend(Unit)
            }
        }
        names.forEach { resolver.registerContentObserver(Settings.Global.getUriFor(it), false, observer) }
        trySend(Unit)
        awaitClose { resolver.unregisterContentObserver(observer) }
    }

    /**
     * The person turning debugging back on, after Developer options or USB debugging were off, is
     * the moment a computer or the phone's own adb can start the engine again, so both hear of it.
     */
    private suspend fun watchSwitches() {
        var on: Boolean? = null
        changes(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED, Settings.Global.ADB_ENABLED).collect {
            val now = global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED) != "0" && global(Settings.Global.ADB_ENABLED) == "1"
            // Orither turns USB debugging on itself while it opens: that is no news.
            if (now && on == false && owner == null && !engine.isRunning()) {
                Link.broadcast(id, "retry")
                // The phone's own adb may start it too.
                watch.kick()
            }
            on = now
        }
    }

    private suspend fun discover(): Int? = services.find(AdbServices.CONNECT)

    private fun familiar(): Set<String> = memory.getStringSet(FAMILIAR, null).orEmpty()

    private fun remember(network: String, known: Boolean) = memory.edit {
        putStringSet(FAMILIAR, if (known) familiar() + network else familiar() - network)
    }

    /**
     * The Wi-Fi network, which wireless debugging needs, told apart from others by what it
     * hands out. Android trusts networks by an address apps may not read, so this stands in.
     */
    @Suppress("DEPRECATION") // allNetworks is the only way to see Wi-Fi that is not the default network.
    private fun wifi(): String? {
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        val network = connectivity.allNetworks.firstOrNull {
            val capabilities = connectivity.getNetworkCapabilities(it)
            capabilities != null && capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
                !capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
        } ?: return null
        val link = connectivity.getLinkProperties(network) ?: return null
        val traits = link.routes.filter { it.isDefaultRoute }.mapNotNull { it.gateway?.hostAddress } +
            listOfNotNull(link.interfaceName, link.domains, dhcpServer(link))
        val digest = MessageDigest.getInstance("SHA-256").digest(traits.sorted().joinToString("\n").toByteArray())
        return digest.take(8).joinToString("") { "%02x".format(it) }
    }

    private fun dhcpServer(link: LinkProperties): String? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) link.dhcpServerAddress?.hostAddress else null
}
