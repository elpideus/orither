package dev.orither.feature.helper

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.util.Log
import androidx.annotation.StringRes
import androidx.core.content.edit
import com.flyfishxu.kadb.Kadb
import com.flyfishxu.kadb.cert.KadbCert
import com.flyfishxu.kadb.cert.OkioFilePrivateKeyStore
import com.flyfishxu.kadb.exception.AdbPairAuthException
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.Features
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import javax.net.ssl.SSLException
import okio.Path.Companion.toOkioPath

private const val TAG = "Orither"
private const val PAIRED = "paired"
private const val CHANNEL = "pairing"
private const val NOTIFICATION = 8
private const val REPLY = "code"
private const val ACTION_CODE = "dev.orither.action.PAIRING_CODE"
private const val ACTION_START = "dev.orither.action.START_HELPER"
private const val LOOPBACK = "127.0.0.1"

/** What Wireless debugging lists Orither as, among its paired devices. */
private const val NAME = "Orither"

/** Settings asks for the code for as long as its dialog shows, which the person may take a while to open. */
private const val SEEK_PAIRING_FOR_MS = 10 * 60_000L

/** adbd stops waiting for a code once Settings closes its dialog, so a code typed late finds nothing. */
private const val PAIRING_PORT_WITHIN_MS = 10_000L
private const val CONNECT_WITHIN_MS = 5_000
private const val ANSWER_WITHIN_MS = 20_000
private const val ENGINE_WITHIN_MS = 10_000L
private const val ENGINE_POLL_MS = 250L
private const val DONE_SHOWN_MS = 60_000L

/** Whether the phone's own adb has the engine running: see [OwnAdb.start]. */
internal enum class Started {
    /** An engine runs. */
    YES,

    /** Not now, for a reason that may pass by itself, as Wi-Fi not joined yet after a restart. */
    NOT_YET,

    /** Not without the person: not set up, a key the phone refused, Developer options off, or a network Android would ask about. */
    NO,
}

/** How the setup stands, for the Home screen. [problem] is the last thing that went wrong, in words. */
internal data class OwnState(
    val paired: Boolean,
    val waiting: Boolean = false,
    val working: Boolean = false,
    @param:StringRes val problem: Int? = null,
)

/**
 * The phone's own adb client. It pairs once with the phone's own Wireless debugging, with a code
 * typed into a notification since Settings closes its pairing dialog once it leaves the screen,
 * and then starts the engine itself: after a restart, and whenever the engine dies, with no
 * computer. Wireless debugging is opened and put back the way [Helper] opens it for a computer.
 *
 * The key pair is a full adb login to this phone, so it is kept in the app's private files and
 * never leaves the phone.
 */
internal class OwnAdb(private val context: Context, private val engine: EngineClient, private val helper: Helper) {
    private val memory = context.getSharedPreferences("own-adb", Context.MODE_PRIVATE)
    private val services = AdbServices(context)
    private val notifications = context.getSystemService(NotificationManager::class.java)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private val current = MutableStateFlow(OwnState(memory.getBoolean(PAIRED, false)))
    private var seeking: Job? = null

    /** The setup as it stands. */
    val state: StateFlow<OwnState> = current

    /** Wireless debugging came with Android 11. */
    val supported: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

    private var paired: Boolean
        get() = memory.getBoolean(PAIRED, false)
        set(value) {
            memory.edit { putBoolean(PAIRED, value) }
            current.update { it.copy(paired = value) }
        }

    init {
        KadbCert.configure(OkioFilePrivateKeyStore(context.filesDir.resolve("adb/key.pem").toOkioPath()))
    }

    /**
     * Wireless debugging's row in Developer options, highlighted. Android has no way to open
     * its own page.
     */
    fun wirelessDebugging(): Intent = Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .putExtra(FRAGMENT_KEY, WIRELESS_ROW)
        .putExtra(FRAGMENT_ARGUMENTS, Bundle().apply { putString(FRAGMENT_KEY, WIRELESS_ROW) })

    /**
     * Begins the setup: a notice that asks for the pairing code as soon as Wireless debugging
     * shows one. False when the person gets no notifications from Orither, which the code needs.
     */
    fun beginPairing(): Boolean {
        if (!notice(R.string.own_notice_seeking)) {
            current.update { it.copy(problem = R.string.own_no_notifications) }
            return false
        }
        current.update { it.copy(waiting = true, problem = null) }
        seekPairing()
        return true
    }

    /** The person typed [text] into the notice. */
    fun typed(text: String) {
        seeking?.cancel()
        scope.launch { pair(text) }
    }

    /** The person asked for the engine now, on the Home screen or a notice: Android may ask them about this network. */
    fun startAsked() {
        notifications.cancel(NOTIFICATION)
        scope.launch {
            // The watch may be resting: it should see the new engine at once.
            if (start(quiet = false) == Started.YES) helper.watch.kick()
        }
    }

    /**
     * Starts the engine with the phone's own adb, unless one runs. [quiet] keeps Android from asking
     * the person about a network Orither has not seen Wireless debugging open on.
     */
    suspend fun start(quiet: Boolean = true): Started = lock.withLock { startEngine(quiet, setup = false) }

    /** Shows the person the pairing notice the moment Wireless debugging waits for a code. */
    private fun seekPairing() {
        seeking?.cancel()
        seeking = scope.launch {
            if (services.find(AdbServices.PAIRING, SEEK_PAIRING_FOR_MS) != null) {
                notice(R.string.own_notice_type, ask = true, alert = true)
            } else {
                notifications.cancel(NOTIFICATION)
                current.update { it.copy(waiting = false) }
            }
        }
    }

    private suspend fun pair(text: String) = lock.withLock {
        val code = pairingCode(text) ?: return@withLock failed(R.string.own_code_unclear, ask = true)
        current.update { it.copy(working = true, problem = null) }
        notice(R.string.own_pairing)
        try {
            val port = services.find(AdbServices.PAIRING, PAIRING_PORT_WITHIN_MS)
                ?: return@withLock failed(R.string.own_no_dialog, ask = true)
            val pairing = runCatching { Kadb.pair(LOOPBACK, port, code, NAME) }
            pairing.exceptionOrNull()?.let {
                Log.w(TAG, "pairing with the phone's own Wireless debugging failed", it)
                return@withLock failed(R.string.own_code_wrong, ask = true)
            }
            Log.i(TAG, "paired with the phone's own Wireless debugging")
            paired = true
            // Without it Orither cannot turn Wireless debugging on by itself, so the pairing is no use.
            if (!granted() && !grant()) {
                paired = false
                return@withLock failed(R.string.own_not_granted, ask = false)
            }
            when (startEngine(quiet = false, setup = true)) {
                Started.YES -> {
                    helper.watch.kick()
                    done()
                }
                else -> failed(R.string.own_not_started, ask = false)
            }
        } finally {
            current.update { it.copy(working = false) }
        }
    }

    /**
     * Once, right after pairing, while the person has Wireless debugging on: the grant that lets
     * Orither turn Wireless debugging on by itself from now on. Xiaomi's phones refuse it unless
     * "USB debugging (Security settings)" is on. Then [startEngine] with `setup` lets the engine
     * capture the screen without Android asking, and starts it.
     */
    private suspend fun grant(): Boolean {
        val port = services.find(AdbServices.CONNECT) ?: return false
        runCatching { connected(port) { adb -> adb.run("grant", "pm grant ${context.packageName} ${Manifest.permission.WRITE_SECURE_SETTINGS}") } }
            .onFailure { Log.w(TAG, "the phone's own adb could not connect", it) }
        return granted()
    }

    private suspend fun startEngine(quiet: Boolean, setup: Boolean): Started {
        if (!supported || !paired) return Started.NO
        val running = engine.isRunning()
        if (running && !setup) return Started.YES
        try {
            helper.withWireless(quiet) { port ->
                connected(port) { adb ->
                    if (setup) adb.run("screen capture", "appops set ${context.packageName} PROJECT_MEDIA allow")
                    if (!running) adb.run("engine", engine.launchCommand)
                }
            }
        } catch (unopened: Helper.Unopened) {
            Log.i(TAG, "the phone cannot start the engine itself now: ${unopened.state}")
            val next = startedAfter(unopened.state)
            if (unopened.state == "unfamiliar" && !setup) notice(R.string.own_new_network, start = true)
            return next
        } catch (failure: Exception) {
            if (!refused(failure)) {
                Log.w(TAG, "the phone's own adb failed", failure)
                return Started.NOT_YET
            }
            // Revoking debugging authorizations forgets paired devices too, as does Forget in Wireless debugging.
            Log.w(TAG, "the phone refused its own adb key: ${failure.message}")
            paired = false
            failed(R.string.own_refused, ask = false)
            return Started.NO
        }
        val up = withTimeoutOrNull(ENGINE_WITHIN_MS) {
            while (!engine.isRunning()) delay(ENGINE_POLL_MS)
        } != null
        Log.i(TAG, if (up) "the phone's own adb started the engine" else "the engine did not start from the phone's own adb")
        return if (up) Started.YES else Started.NOT_YET
    }

    /** One adb connection to this phone, with Orither's own key. */
    private suspend fun <T> connected(port: Int, use: (Kadb) -> T): T = withContext(Dispatchers.IO) {
        Kadb.create(LOOPBACK, port, CONNECT_WITHIN_MS, ANSWER_WITHIN_MS).use(use)
    }

    /** Runs [command] in adb's shell. Only [what] is logged: the engine's command carries its secret. */
    private fun Kadb.run(what: String, command: String) {
        val result = shell(command)
        if (result.exitCode != 0) Log.w(TAG, "the phone's own adb: $what exited ${result.exitCode}: ${result.errorOutput.take(200)}")
    }

    private fun granted() =
        context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED

    private fun done() {
        current.update { it.copy(waiting = false, problem = null) }
        notice(R.string.own_done, timeout = DONE_SHOWN_MS)
    }

    private fun failed(@StringRes why: Int, ask: Boolean) {
        current.update { it.copy(waiting = ask, problem = why) }
        notice(why, ask = ask, alert = true)
    }

    /**
     * Posts the notice with [text]: with a field for the pairing code when [ask], a tap that starts
     * the engine when [start]. False when the person gets no notifications from Orither.
     */
    @SuppressLint("InlinedApi") // FLAG_MUTABLE: earlier Androids make every PendingIntent mutable.
    private fun notice(
        @StringRes text: Int,
        ask: Boolean = false,
        alert: Boolean = false,
        start: Boolean = false,
        timeout: Long = 0,
    ): Boolean {
        if (!notifications.areNotificationsEnabled()) return false
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.own_channel), NotificationManager.IMPORTANCE_HIGH),
        )
        if (notifications.getNotificationChannel(CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE) return false
        val words = context.getString(text)
        val tap = if (start) {
            PendingIntent.getBroadcast(context, 2, Intent(context, OwnAdbReceiver::class.java).setAction(ACTION_START), PendingIntent.FLAG_IMMUTABLE)
        } else {
            PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        }
        val builder = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.own_title))
            .setContentText(words)
            .setStyle(Notification.BigTextStyle().bigText(words))
            .setContentIntent(tap)
            .setOnlyAlertOnce(!alert)
            .setAutoCancel(!ask)
        if (timeout > 0) builder.setTimeoutAfter(timeout)
        if (ask) {
            // A reply needs a PendingIntent Android may add the typed text to.
            val reply = PendingIntent.getBroadcast(
                context,
                1,
                Intent(context, OwnAdbReceiver::class.java).setAction(ACTION_CODE),
                PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val field = RemoteInput.Builder(REPLY).setLabel(context.getString(R.string.own_code_label)).build()
            builder.addAction(
                Notification.Action.Builder(null, context.getString(R.string.own_code_action), reply).addRemoteInput(field).build(),
            )
        }
        return runCatching { notifications.notify(NOTIFICATION, builder.build()) }.isSuccess
    }

    internal companion object {
        private const val FRAGMENT_KEY = ":settings:fragment_args_key"
        private const val FRAGMENT_ARGUMENTS = ":settings:show_fragment_args"
        private const val WIRELESS_ROW = "toggle_adb_wireless"

        /** The 6 digits of a pairing code as typed, with whatever else the person typed around them left out. */
        fun pairingCode(text: String): String? {
            val digits = text.mapNotNull { c -> Character.digit(c, 10).takeIf { it >= 0 } }.joinToString("")
            return digits.takeIf { it.length == 6 }
        }

        /** TLS alerts with which adbd turns away a key it does not keep. */
        private val REFUSALS = listOf("CERTIFICATE_UNKNOWN", "CERTIFICATE_REQUIRED", "UNKNOWN_CA", "ACCESS_DENIED", "BAD_CERTIFICATE")

        /**
         * Whether [failure] is adbd refusing this phone's own key, as after Revoke debugging
         * authorizations. With TLS 1.3 the refusal comes after the handshake, as an alert on the
         * first read, which Kadb passes on as it is rather than as [AdbPairAuthException].
         */
        fun refused(failure: Throwable): Boolean = generateSequence(failure) { it.cause }.any { cause ->
            cause is AdbPairAuthException ||
                (cause is SSLException && REFUSALS.any { cause.message.orEmpty().uppercase().contains(it) })
        }

        /** What a failed open of Wireless debugging ([Helper.withWireless]) means for trying again. */
        fun startedAfter(state: String): Started = when (state) {
            // No Wi-Fi yet, adbd slow to announce itself, or a computer starting the engine already.
            "wifi", "unreachable", "busy" -> Started.NOT_YET
            else -> Started.NO
        }
    }
}

/** The pairing code typed into the notice, and a tap on the notice that starts the engine. */
class OwnAdbReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val own = Features.helper.own
        when (intent.action) {
            ACTION_CODE -> RemoteInput.getResultsFromIntent(intent)?.getCharSequence(REPLY)?.let { own.typed(it.toString()) }
            ACTION_START -> own.startAsked()
        }
    }
}
