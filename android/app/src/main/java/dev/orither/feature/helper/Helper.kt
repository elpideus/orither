package dev.orither.feature.helper

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.database.ContentObserver
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.Access
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.access.Need
import dev.orither.feature.access.What
import dev.orither.feature.body
import dev.orither.feature.cancelApart
import dev.orither.feature.flag
import dev.orither.feature.helper.WirelessDebugging.Answer
import dev.orither.feature.notifyApart
import dev.orither.feature.number
import dev.orither.link.Link
import dev.orither.link.LinkStream
import dev.orither.link.Peer
import java.net.InetAddress
import java.net.Socket
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

private const val TAG = "Orither"
internal const val WIRELESS = "adb_wifi_enabled"
private const val OURS = "turned-on-in-start"

/** How long after the person did something on the phone Android may ask them about the network they are on. */
private const val AT_THE_PHONE_MS = 5 * 60_000L

/** How often to look whether Android's question is still open. */
private const val LOOK_AT_QUESTION_MS = 500L

/** Whose window Android's questions are. */
private const val SYSTEM_UI = "com.android.systemui"
private const val NETWORK_NOTIFICATION = 18

/** The same channel as the word on the 7-day limit: both are quiet. */
private const val QUIET_CHANNEL = "helper"

/** The phone's own adb ([OwnAdb]), beside the computers. */
internal const val OWN = "own"

/** Allowing closes Android's question a moment before the setting changes. */
private const val SETTLE_MS = 1_500L

/** A computer needs seconds. This is for one that went quiet before saying it was done. */
private const val OPEN_FOR_MS = 120_000L

/** How long a computer, or the phone's own adb, has to open Wireless debugging after the person tapped to allow it. */
private const val OPENS_WITHIN_MS = 10_000L

/** How long to look for an open port, where only that says whether Wireless debugging is on. */
private const val LOOKS_FOR_MS = 1_000L

/** How long the engine has to start and say whether the network is allowed for good. */
private const val STARTS_WITHIN_MS = 15_000L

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
    val stopped: StoppedBody? = null,
)

@Serializable
private data class Opened(val state: String, val port: Int? = null)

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

    /** Who has Wireless debugging open now: several computers may, and it closes behind the last one. */
    private val openFor = mutableSetOf<String>()

    /** Whose turn it is to start the engine, among the computers and the phone's own adb. */
    val turn = Turn(engine::isRunning, SystemClock::elapsedRealtime)

    @Volatile private var port: Int? = null
    private var ending: Job? = null
    private var asked: Job? = null
    @Volatile private var askingHere: Job? = null
    private val networks = Networks(context)
    private val known = networks.memory
    private val debugging = DebuggingSwitches(context)
    private val wirelessSwitch = HiddenSwitch { Settings.Global.getInt(resolver, WIRELESS, 0) == 1 }

    private val presence = Presence(AT_THE_PHONE_MS, SystemClock::elapsedRealtime)
    private val back = MutableStateFlow<String?>(null)

    /**
     * What keeps the engine from coming back by itself after a restart, by its id in [Need], or
     * null if it does. Right once [learn] has looked.
     */
    val keptFrom: StateFlow<String?> = back

    /** Android's 7-day limit on computers' keys, which Orither turns off once it has told the person. */
    val limit = KeyLimit(context) { Link.peers.value.isNotEmpty() && Features.switches.isOn(What.RESTARTS) }

    /** The phone's own adb, once paired with its own Wireless debugging: it starts the engine with no computer. */
    val own = OwnAdb(context, engine, this)

    /** Watches the engine, starts it again with the phone's own adb, and tells the computers when that cannot. */
    val watch = Watch(context, engine, scope, restart = { own.start() }) { stopped ->
        if (stopped.why == Why.DEVELOPER_OPTIONS) limit.resetByAndroid()
        Link.broadcast(id, "lost", body(stopped.body()))
    }

    private val question = WifiQuestion(known, { networks.here() }, watch.running, scope, wifiNotice())

    private val wireless = WirelessDebugging(setting(), note(), startsOfThePhone(), scope) { allowHere() }

    /** Whether Wireless debugging is being opened now, or was a moment ago with what came of it. */
    private val opening = MutableStateFlow(false)
    @Volatile private var lastOpened: String? = null
    private val checking = MutableStateFlow(false)

    /**
     * From the person's tap to allow this Wi-Fi ([allowHere]) until Orither knows what came of it,
     * which is when [keptFrom] is right. It lasts as long as Android's question.
     */
    val checkingHere: StateFlow<Boolean> = checking

    init {
        scope.launch { changes().drop(1).collect { wirelessSwitch.changed() } }
        scope.launch { lock.withLock { wireless.recover() } }
        back.value = keptFrom()
        scope.launch { merge(networks.changes(), watch.running.map {}).conflate().collect { learn() } }
        watch.start()
        scope.launch { limit.apply() }
        scope.launch {
            changes(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED).drop(1).collect {
                debugging.developerChanged()
                back.value = keptFrom()
            }
        }
        scope.launch { watchSwitches() }
        scope.launch { watchWifi() }
    }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        "status" -> body(status())
        "open" -> body(
            lock.withLock {
                // The person pressed "Ask again" at the computer, and expects the question here.
                if (body.flag("asked")) presence.acted()
                opening { open(body.flag("quiet"), peer) }
            },
        )
        "turn" -> body(mapOf("start" to turn.take(peer)))
        "network" -> body(mapOf("state" to network(body.flag("ask"), peer).id))
        else -> super.call(method, body, peer)
    }

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        if (method == "close") lock.withLock { closeFor(peer) }
    }

    override fun connected(peer: Peer) {
        watch.kick()
        scope.launch { limit.apply() }
    }

    /** With no computer left, nothing needs the 7-day limit off. */
    override fun unlinked(peer: String) {
        if (Link.peers.value.isEmpty()) limit.release()
    }

    override fun turnedOff(what: What) {
        if (what == What.RESTARTS) limit.release()
    }

    /** A computer asks this after it starts the engine, which is when the watch should see the new one. */
    private suspend fun status(): Status {
        val running = engine.isRunning()
        if (running) watch.kick()
        val stopped = watch.explained(if (running) runCatching { engine.debugging() }.getOrNull() else null)
        if (running) limit.apply()
        return Status(running, engine.launchCommand, Build.MODEL, canReturn(), stopped = stopped?.body())
    }

    private fun Stopped.body() = StoppedBody(why.id, at, before.timeout, before.keys)

    /**
     * What a feature that needs the engine answers while it is not running, rather than seem to
     * work: [only] is what Android lets only the engine do.
     */
    fun missing(only: String): String {
        val next = when {
            developerOff() ->
                "Developer options are off on your phone: turn them on again, with USB debugging."
            back.value == Need.NETWORK -> "It starts over Wi-Fi only where you allowed it: open Orither on your phone to allow it here, or connect the USB cable once."
            back.value == Need.WIFI -> "It starts once your phone is on a Wi-Fi where you allowed it."
            own.state.value.paired -> "Your phone is starting it again."
            canReturn() -> "Your computer is starting it again."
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
        scope.launch { lock.withLock { closeFor(peer) } }
    }

    private suspend fun open(quiet: Boolean, peer: String): Opened {
        // For a computer that is the same: it takes a cable.
        if (!canReturn()) return Opened("permission")
        // The person's way to keep debugging off, which Orither does not undo.
        if (developerOff()) return Opened("developer")
        val network = networks.here() ?: return Opened("wifi")
        // Read now, since the question uses it up. The phone's own adb asks only after a tap, and a
        // computer that comes because of one may be slow.
        val expected = peer == OWN || presence.expects
        val on = wireless.onAt(
            network,
            known,
            presence,
            quiet,
            starting = {
                keepUsbDebugging()
                limit.apply()
                openFor += peer
            },
            asked = {
                back.value = keptFrom()
                if (!quiet) {
                    if (peer != OWN) Link.notify(peer, id, "asking")
                    if (!expected) showAsking()
                }
            },
        )
        if (on == null) {
            question.raise(network)
            return Opened("unfamiliar")
        }
        if (on.answer != Answer.NONE) hideAsking()
        back.value = keptFrom()
        val found = on.port
        if (!on.answer.open || found == null) {
            // Where it did not come on, an answer may still come, and is waited for.
            if (on.answer.open) closeFor(peer) else done(peer)
            return Opened(
                when {
                    on.answer.open -> "unreachable"
                    on.answer == Answer.NO_WIFI -> "wifi"
                    quiet -> "unfamiliar"
                    else -> "denied"
                },
            )
        }
        port = found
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
            if (openFor.any { it != OWN }) throw Unopened("busy")
            opening { open(quiet, OWN) }
        }
        val port = opened.port ?: throw Unopened(opened.state)
        try {
            return use(port)
        } finally {
            withContext(NonCancellable) { lock.withLock { closeFor(OWN) } }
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
        if (debugging.usb() == "1") return
        runCatching { Settings.Global.putInt(resolver, Settings.Global.ADB_ENABLED, 1) }
            .onFailure { Log.w(TAG, "USB debugging stays off: ${it.message}") }
    }

    /** Android's setting, as [WirelessDebugging] sees it. */
    private fun setting() = object : WirelessSetting {
        override var isOn: Boolean
            get() = isWirelessOn()
            set(value) {
                val number = if (value) 1 else 0
                wirelessSwitch.known = value
                if (value) Settings.Global.putInt(resolver, WIRELESS, number) else runCatching { Settings.Global.putInt(resolver, WIRELESS, number) }
            }

        override suspend fun look() {
            if (!staysOn() || wirelessSwitch.isCertain) return
            wirelessSwitch.known = note().boot != null ||
                runCatching { engine.debugging().wireless == "1" }.getOrNull() ?: (services.find(AdbServices.CONNECT, LOOKS_FOR_MS) != null)
        }

        override val changes: Flow<Unit> get() = changes()

        override val staysOn = staysOn()

        override val questionShown: Flow<Unit> = flow {
            while (isAsking() != true) delay(LOOK_AT_QUESTION_MS)
            emit(Unit)
        }

        /** Only the engine sees whose window is in front. */
        override val questionClosed: Flow<Unit> = flow {
            var seen = false
            while (true) {
                // The engine may come back while the question is open, as over a cable.
                val front = runCatching { engine.foreground()?.packageName }.getOrDefault(SYSTEM_UI.takeIf { seen })
                if (front == SYSTEM_UI) {
                    seen = true
                } else if (seen) {
                    delay(SETTLE_MS)
                    return@flow emit(Unit)
                }
                delay(LOOK_AT_QUESTION_MS)
            }
        }

        override suspend fun isAsking(): Boolean? = runCatching { engine.foreground()?.packageName == SYSTEM_UI }.getOrNull()

        override val hasWifi: Boolean get() = networks.here() != null
        override val wifiGone: Flow<Unit> get() = networks.changes().filter { networks.here() == null }

        override suspend fun port(): Int? = services.find(AdbServices.CONNECT)

        override suspend fun answers(port: Int): Boolean = services.answers(port)
    }

    private fun note() = object : WirelessNote {
        override var boot: Int?
            get() = memory.getInt(OURS, 0).takeIf { memory.contains(OURS) }
            // At once, not soon: the app may be stopped right after.
            set(value) = memory.edit(commit = true) { if (value == null) remove(OURS) else putInt(OURS, value) }
    }

    private fun startsOfThePhone() = Settings.Global.getInt(resolver, Settings.Global.BOOT_COUNT, 0)

    private suspend fun opening(open: suspend () -> Opened): Opened {
        opening.value = true
        try {
            return open().also { lastOpened = it.state }
        } finally {
            opening.value = false
        }
    }

    /** The answers of `helper/network`. */
    private enum class Here(val id: String) {
        ALLOWED("allowed"), ONCE("once"), REFUSED("refused"), UNANSWERED("unanswered"), UNKNOWN("unknown"),
        NO_WIFI("no-wifi"), DEVELOPER("developer"), PERMISSION("permission"), NEVER("never"),
    }

    /**
     * Whether Android opens Wireless debugging for good on this Wi-Fi, which is what brings the
     * engine back after a restart. With [ask] it asks the person where they have not allowed it
     * yet: they are at the phone, setting it up.
     */
    private suspend fun network(ask: Boolean, peer: String): Here = lock.withLock {
        if (!own.supported) return Here.NEVER
        if (!access.isGranted(context)) return Here.PERMISSION
        if (developerOff()) return Here.DEVELOPER
        val network = networks.here() ?: return Here.NO_WIFI
        learn()
        if (known.allowed(network)) return Here.ALLOWED
        if (!ask) return Here.UNKNOWN
        keepUsbDebugging()
        openFor += peer
        try {
            val (answer, isForGood) = wireless.ask(
                engineSays = { runCatching { engine.allowsHere() }.getOrNull() },
                asked = {
                    known.learn(network, false)
                    presence.used()
                    back.value = keptFrom()
                    if (peer != OWN) Link.notify(peer, id, "asking")
                },
            )
            if (answer != Answer.NONE) hideAsking()
            if (isForGood) known.learn(network, true)
            back.value = keptFrom()
            when {
                isForGood -> Here.ALLOWED.also { if (!engine.isRunning()) Link.broadcast(id, "retry") }
                answer == Answer.ALLOWED -> Here.ONCE.also { known.untell(network) }
                answer == Answer.CLOSED -> Here.REFUSED
                answer == Answer.NO_WIFI -> Here.NO_WIFI
                else -> Here.UNANSWERED
            }
        } finally {
            done(peer)
        }
    }

    /** Has the engine, when it runs, correct what Orither remembers of the Wi-Fi the phone is on. */
    private suspend fun learn() {
        if (engineRuns()) {
            debugging.engineRuns()
            question.engineRuns()
        }
        val network = networks.here()
        if (network != null) runCatching { engine.allowsHere() }.getOrNull()?.let { known.learn(network, it) }
        back.value = keptFrom()
    }

    /** Whether the engine can start without a cable at all: Android 10 has no Wireless debugging. */
    fun canReturn() = own.supported && access.isGranted(context)

    private fun keptFrom(): String? {
        if (access.isGranted(context) && developerOff()) return Need.DEVELOPER
        if (!canReturn()) return Need.EXTENDED
        val network = networks.here() ?: return Need.WIFI
        return Need.NETWORK.takeUnless { known.allowed(network) }
    }

    /**
     * The person tapped to allow it where the phone is: Android asks them now. Without the engine,
     * the computers or the phone's own adb start it with the same open. They have nothing to do while it runs.
     */
    fun allowHere() {
        presence.acted(tapped = true)
        context.getSystemService(NotificationManager::class.java).cancelApart(NETWORK_NOTIFICATION)
        // Without the engine nothing sees a refusal, so a second tap must not wait for the first to run out.
        val last = askingHere
        checking.value = true
        val now = scope.launch(start = CoroutineStart.LAZY) {
            last?.cancelAndJoin()
            try {
                val runs = engine.isRunning()
                when {
                    !runs && own.state.value.paired -> own.startAsked()
                    !runs && Link.peers.value.any { it.online } -> Link.broadcast(id, "retry")
                    else -> {
                        network(ask = true, OWN)
                        return@launch
                    }
                }
                withTimeoutOrNull(OPENS_WITHIN_MS) { opening.first { it } } ?: return@launch
                opening.first { !it }
                if (lastOpened == "ready") withTimeoutOrNull(STARTS_WITHIN_MS) { back.first { it != Need.NETWORK } }
            } finally {
                // The next try goes on checking.
                if (askingHere === coroutineContext.job) checking.value = false
            }
        }
        askingHere = now
        now.start()
    }

    /** The notice about the Wi-Fi the phone is on, see [WifiQuestion]. A tap on it is [allowHere]. */
    private fun wifiNotice() = object : WifiNotice {
        private val notifications get() = context.getSystemService(NotificationManager::class.java)

        override fun show(): Boolean {
            if (!notifications.areNotificationsEnabled()) return false
            notifications.createNotificationChannel(
                NotificationChannel(QUIET_CHANNEL, context.getString(R.string.helper_channel), NotificationManager.IMPORTANCE_LOW),
            )
            val tap = PendingIntent.getBroadcast(context, 0, Intent(context, AllowHereReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
            val text = context.getString(R.string.network_text)
            val notice = Notification.Builder(context, QUIET_CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(context.getString(R.string.network_title))
                .setContentText(text)
                .setStyle(Notification.BigTextStyle().bigText(text))
                .setContentIntent(tap)
                .setAutoCancel(true)
            return runCatching { notifications.notifyApart(NETWORK_NOTIFICATION, notice) }.isSuccess
        }

        override fun takeBack(): Boolean = notifications.takeAway(NETWORK_NOTIFICATION)
    }

    private fun engineRuns() = watch.running.value

    /** Whether the person turned Developer options off, their way to keep debugging off. */
    private fun developerOff() = debugging.developer() == "0"

    /**
     * Android's question about the network can vanish before anyone sees it, as when a tap lands on
     * the screen under it the moment it appears, and Android does not ask again by itself. So the
     * phone says so in a notice of its own, which opens Wireless debugging: turning it on there asks
     * again. It goes once the person answered, or when the answer would come too late to matter.
     * Whoever tapped here to be asked needs no such word: no computer asked, and it would cover the question.
     */
    private fun showAsking() {
        val notifications = context.getSystemService(NotificationManager::class.java)
        if (!notifications.areNotificationsEnabled()) return
        val channel = NotificationChannel(ASKING_CHANNEL, context.getString(R.string.asking_channel), NotificationManager.IMPORTANCE_HIGH)
        notifications.createNotificationChannel(channel)
        val settings = own.wirelessDebugging().addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val open = PendingIntent.getActivity(context, ASKING_NOTIFICATION, settings, PendingIntent.FLAG_IMMUTABLE)
        val text = context.getString(if (staysOn()) R.string.asking_text_on else R.string.asking_text)
        val notice = Notification.Builder(context, ASKING_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.asking_title))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setAutoCancel(true)
        if (runCatching { notifications.notifyApart(ASKING_NOTIFICATION, notice) }.isFailure) return
        asked?.cancel()
        asked = scope.launch {
            withTimeoutOrNull(ASKING_NOTICE_MS) { if (staysOn()) awaitCancellation() else changes().first { isWirelessOn() } }
            notifications.cancelApart(ASKING_NOTIFICATION)
        }
    }

    /** Android's question is answered, or gone with the Wi-Fi. */
    private fun hideAsking() {
        asked?.cancel()
        context.getSystemService(NotificationManager::class.java).takeAway(ASKING_NOTIFICATION)
    }

    /** Takes a notice away and says whether it was there. Android counts also the taking away of what is not. */
    private fun NotificationManager.takeAway(id: Int): Boolean {
        val isThere = runCatching { activeNotifications.any { it.id == id } }.getOrDefault(false)
        if (isThere) cancelApart(id)
        return isThere
    }

    /** [peer] is done with it. */
    private suspend fun closeFor(peer: String) {
        if (peer in openFor && done(peer)) wireless.off()
    }

    /** Nobody needs it any longer. What this cancels may be the one that calls it. */
    private suspend fun close() = withContext(NonCancellable) {
        openFor.toList().forEach(::done)
        wireless.off()
    }

    /** Whether [peer] was the last to have it open. */
    private fun done(peer: String): Boolean {
        openFor -= peer
        if (openFor.isNotEmpty()) return false
        ending?.cancel()
        port = null
        return true
    }

    /** See [WirelessSetting.staysOn]. */
    private fun staysOn() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN

    private fun isWirelessOn() = wirelessSwitch.isOn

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
     * Developer options are enough for that: what opens then turns USB debugging on ([keepUsbDebugging]).
     */
    private suspend fun watchSwitches() {
        var developer: Boolean? = null
        var usb: Boolean? = null
        changes(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED, Settings.Global.ADB_ENABLED).collect {
            // Where the phone does not say, any change may be the person turning them back on.
            val developerNow = !developerOff()
            val usbNow = developerNow && debugging.usb() != "0"
            val turnedOn = (developerNow && developer == false) || (usbNow && usb == false)
            developer = developerNow
            usb = usbNow
            // Orither turns USB debugging on itself while it opens: that is no news.
            if (turnedOn && openFor.isEmpty() && !engine.isRunning()) {
                Link.broadcast(id, "retry")
                // The phone's own adb may start it too.
                watch.kick()
            }
        }
    }

    /**
     * Has the computers start the engine once the phone joins a Wi-Fi where it can. After a restart
     * the link may come up over mobile data first, and a computer that heard "wifi" from [open] tries
     * again only after ever longer waits.
     */
    private suspend fun watchWifi() {
        var before = networks.here()
        networks.changes().conflate().collect {
            val now = networks.here()
            val joined = now != null && now != before && known.allowed(now)
            before = now
            if (joined && access.isGranted(context) && openFor.isEmpty() && !engine.isRunning()) Link.broadcast(id, "retry")
        }
    }
}
