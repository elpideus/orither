package dev.orither.engine

import android.content.Context
import android.os.ParcelFileDescriptor
import java.io.BufferedInputStream
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import kotlin.random.Random
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.DisposableHandle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.InternalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject

/** The app's connection to the engine process. */
class EngineClient(context: Context) {
    private val apk = context.packageCodePath
    private val secret = Handshake.secret(context.filesDir.resolve("engine.secret"))

    /**
     * The shell command that starts the engine, to run over adb. It first ends any
     * engine left by an older install. The class name is split by a variable so
     * that the shell running this very command does not match the pattern.
     */
    val launchCommand: String
        get() = "E=${Main::class.java.name.removeSuffix(".Main")}; pkill -f \"\$E[.]Main\"; " +
            "mkdir -p $WORK_DIR; CLASSPATH=$apk setsid nohup app_process / \$E.Main ${secret.toHexString()} " +
            ">$WORK_DIR/engine.log 2>&1 &"

    /** Whether the engine is running, and speaks this version of the protocol. */
    suspend fun isRunning(): Boolean = version() == Protocol.VERSION

    /** The protocol version of the engine on the port, or null when none answers. An older one is still alive. */
    suspend fun version(): Int? = withContext(Dispatchers.IO) {
        runCatching { request(JSONObject().put("op", "hello")).getInt("version") }.getOrNull()
    }

    /**
     * Has the engine install [apk], an update of this app it was checked to be. On success Android
     * ends this app on the way, so this seldom returns; it throws what `pm` said otherwise.
     */
    suspend fun install(apk: File) = withContext(Dispatchers.IO) {
        open().use { socket ->
            socket.soTimeout = INSTALL_WITHIN_MS
            val output = socket.getOutputStream()
            Protocol.write(output, JSONObject().put("op", "install").put("size", apk.length()))
            apk.inputStream().use { it.copyTo(output, BUFFER) }
            output.flush()
            checked(Protocol.read(socket.getInputStream()))
        }
    }

    /** How debugging stood when the running engine started. */
    suspend fun debugging(): Debugging = withContext(Dispatchers.IO) {
        Debugging.fromJson(request(JSONObject().put("op", "debugging")).getJSONObject("debugging"))
    }

    /**
     * Holds a connection to the engine until it ends, which is when the engine dies: the phone
     * closes the socket the moment the process goes, so this costs nothing while it waits.
     * [started] gets how debugging stood as that engine started. Throws when no engine answers.
     */
    suspend fun watch(started: (Debugging) -> Unit) = withContext(Dispatchers.IO) {
        open().use { socket ->
            val cancel = launchClosing(socket)
            try {
                Protocol.write(socket.getOutputStream(), JSONObject().put("op", "watch"))
                started(Debugging.fromJson(checked(Protocol.read(socket.getInputStream())).getJSONObject("debugging")))
                socket.soTimeout = 0
                // The engine never writes again: the read ends with the connection.
                runCatching { while (socket.getInputStream().read() >= 0) { /* nothing ever comes */ } }
                // A cancelled watch closed the socket itself, which is no death.
                ensureActive()
            } finally {
                cancel.dispose()
            }
        }
    }

    /** Runs commands about this app with the engine's rights. Returns those that failed. */
    suspend fun grant(commands: List<List<String>>): JSONArray = withContext(Dispatchers.IO) {
        val list = JSONArray(commands.map(::JSONArray))
        request(JSONObject().put("op", "grant").put("commands", list)).getJSONArray("failed")
    }

    /**
     * Runs `am start` with [arguments], which works from the background too. With a
     * capture's [session], the activity starts on the display that capture made.
     */
    suspend fun startActivity(arguments: List<String>, session: String? = null): Boolean = withContext(Dispatchers.IO) {
        val request = JSONObject().put("op", "activity").put("arguments", JSONArray(arguments))
        if (session != null) request.put("session", session)
        request(request).getBoolean("started")
    }

    /** This device's Bluetooth address, which an app cannot read for itself. */
    suspend fun bluetoothAddress(): String = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "bluetooth")).getString("address")
    }

    /** Calls [changed] for each clipboard change, until the connection breaks. */
    suspend fun followClipboard(changed: (JSONObject) -> Unit) = withContext(Dispatchers.IO) {
        open().use { socket ->
            val cancel = launchClosing(socket)
            try {
                val input = BufferedInputStream(socket.getInputStream())
                Protocol.write(socket.getOutputStream(), JSONObject().put("op", "clipboard"))
                checked(Protocol.read(input))
                // Changes come when the user copies, which may be hours apart.
                socket.soTimeout = 0
                while (true) changed(Protocol.read(input))
            } finally {
                cancel.dispose()
            }
        }
    }

    /** The phone's text conversations, newest first. The app has no SMS access of its own. */
    suspend fun textThreads(): JSONArray = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "threads")).getJSONArray("threads")
    }

    /** The latest messages of one conversation, oldest first. */
    suspend fun texts(thread: Int): JSONArray = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "texts").put("thread", thread)).getJSONArray("texts")
    }

    /** The id of the newest text on the phone. */
    suspend fun newestText(): Long = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "newest-text")).getLong("id")
    }

    /** The `texts` received after the one with id [after], oldest first, and the ids of all that are `unread`. */
    suspend fun textsSince(after: Long): JSONObject = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "texts-since").put("after", after)).getJSONObject("since")
    }

    /** The bytes behind a content URI the app itself may not open. */
    suspend fun read(uri: String): ParcelFileDescriptor = withContext(Dispatchers.IO) {
        val socket = open()
        try {
            Protocol.write(socket.getOutputStream(), JSONObject().put("op", "read").put("uri", uri))
            checked(Protocol.read(socket.getInputStream()))
            socket.soTimeout = 0
            ParcelFileDescriptor.fromSocket(socket)
        } finally {
            socket.close()
        }
    }

    /** Closes [socket] when the calling coroutine is cancelled, to end blocking reads. */
    @OptIn(InternalCoroutinesApi::class)
    private suspend fun launchClosing(socket: Socket): DisposableHandle =
        currentCoroutineContext().job.invokeOnCompletion(onCancelling = true) { socket.close() }

    /**
     * Captures as [session], a name from [newCapture], with scrcpy [options], until it is cancelled or
     * scrcpy ends, and returns only once scrcpy is gone. [begun] says that its channels are there. The
     * engine ends scrcpy as soon as this connection goes, so no capture outlives this app either.
     */
    suspend fun capture(session: String, options: List<String>, channels: Int, begun: () -> Unit) = withContext(Dispatchers.IO) {
        open().use { socket ->
            val gone = CompletableDeferred<Unit>()
            val holding = launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    awaitCancellation()
                } finally {
                    // Only this direction, as the other one says when scrcpy is gone.
                    runCatching { socket.shutdownOutput() }
                    withContext(NonCancellable) { withTimeoutOrNull(GONE_WITHIN_MS) { gone.await() } }
                    socket.close()
                }
            }
            try {
                val request = JSONObject().put("op", "capture").put("session", session).put("apk", apk)
                    .put("options", JSONArray(options)).put("channels", channels)
                Protocol.write(socket.getOutputStream(), request)
                checked(Protocol.read(socket.getInputStream()))
                begun()
                socket.soTimeout = 0
                runCatching { while (socket.getInputStream().read() >= 0) { /* nothing ever comes */ } }
            } finally {
                gone.complete(Unit)
                holding.cancel()
            }
        }
    }

    /** Whether the phone takes a computer's touches, as the engine knows it: see its `touch`. */
    suspend fun touch(): JSONObject = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "touch"))
    }

    /**
     * Whether the person allowed Wireless debugging for good on the Wi-Fi the phone is on, which
     * only the shell may read. Null when the phone does not say, as off Wi-Fi.
     */
    suspend fun allowsHere(): Boolean? = withContext(Dispatchers.IO) {
        val answer = request(JSONObject().put("op", "network"))
        if (answer.has("allowed")) answer.getBoolean("allowed") else null
    }

    /** The app in front on the phone's own screen, or null for the home screen and the like. */
    suspend fun foreground(): RunningApp? = withContext(Dispatchers.IO) {
        val front = request(JSONObject().put("op", "foreground")).optJSONObject("front") ?: return@withContext null
        RunningApp(front.getInt("task"), front.getString("package"))
    }

    /** Moves a running app onto the display of a capture, without starting it again. */
    suspend fun move(session: String, task: Int) = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "move").put("session", session).put("task", task))
        Unit
    }

    /** Whether [app] is on the display that capture [session] made. */
    suspend fun shows(session: String, app: String): Boolean = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "shows").put("session", session).put("package", app)).getBoolean("shows")
    }

    /** Closes the notification shade, which an app may no longer do for itself. */
    suspend fun collapseShade() = withContext(Dispatchers.IO) {
        request(JSONObject().put("op", "collapse"))
        Unit
    }

    /**
     * A socket carrying a call's sound both ways: the other person's voice comes in,
     * and what is written goes into the call. An app's call is named by the app's
     * [uid]; without one, the phone call is meant.
     */
    suspend fun callAudio(uid: Int?): ParcelFileDescriptor = withContext(Dispatchers.IO) {
        val socket = open()
        try {
            val request = JSONObject().put("op", "callaudio")
            if (uid != null) request.put("uid", uid)
            Protocol.write(socket.getOutputStream(), request)
            checked(Protocol.read(socket.getInputStream()))
            socket.soTimeout = 0
            ParcelFileDescriptor.fromSocket(socket)
        } finally {
            socket.close()
        }
    }

    /** A socket connected to one channel of a capture. */
    suspend fun attach(session: String, channel: Int): ParcelFileDescriptor = withContext(Dispatchers.IO) {
        val socket = open()
        try {
            val request = JSONObject().put("op", "attach").put("session", session).put("channel", channel)
            Protocol.write(socket.getOutputStream(), request)
            checked(Protocol.read(socket.getInputStream()))
            socket.soTimeout = 0
            ParcelFileDescriptor.fromSocket(socket)
        } finally {
            socket.close()
        }
    }

    private fun request(message: JSONObject): JSONObject = open().use { socket ->
        Protocol.write(socket.getOutputStream(), message)
        checked(Protocol.read(socket.getInputStream()))
    }

    /**
     * A proven connection to the engine. Something else may sit on the engine's port and
     * never answer, so every step has a time limit; streams lift it once they are set up.
     */
    private fun open(): Socket {
        val socket = Socket()
        try {
            try {
                socket.connect(InetSocketAddress(InetAddress.getLoopbackAddress(), Protocol.PORT), CONNECT_WITHIN_MS)
            } catch (refused: IOException) {
                throw EngineGone(refused)
            }
            socket.tcpNoDelay = true
            socket.soTimeout = HELLO_WITHIN_MS
            check(Handshake.asApp(socket, secret)) { "something else is using the engine's port" }
            socket.soTimeout = ANSWER_WITHIN_MS
        } catch (failed: Exception) {
            socket.close()
            throw failed
        }
        return socket
    }

    private fun checked(reply: JSONObject): JSONObject {
        check(!reply.has("error")) { reply.getString("error") }
        return reply
    }
}

private const val WORK_DIR = "/data/local/tmp/orither"
private const val CONNECT_WITHIN_MS = 2_000
private const val HELLO_WITHIN_MS = 5_000
/** Long enough for the slowest operation, a capture making its display or a phone full of texts. */
private const val ANSWER_WITHIN_MS = 60_000
/** How long scrcpy may take to end. */
private const val GONE_WITHIN_MS = 3_000L
/** Installing takes Play Protect's look and a dex compile, which on a slow phone is minutes. */
private const val INSTALL_WITHIN_MS = 300_000
private const val BUFFER = 64 * 1024

/** A name for a capture, in the form scrcpy takes. */
internal fun newCapture() = "%08x".format(Random.nextInt(Int.MAX_VALUE))

/** The engine does not run. `Features` puts that into words for the person at the computer. */
class EngineGone(cause: Throwable) : IOException("This phone can't do that right now", cause)

/** An app as it runs on the phone, in the task that holds its screens. */
data class RunningApp(val task: Int, val packageName: String)
