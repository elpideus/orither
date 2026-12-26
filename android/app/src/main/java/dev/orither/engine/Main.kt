package dev.orither.engine

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.Looper
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.zip.ZipFile
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject

/**
 * The engine: a small process that runs as Android's `shell` user, which may do
 * what an app may not, such as capturing the screen and injecting input. It is
 * started once over adb and outlives the adb connection. It has no framework
 * context and does exactly what its operations below spell out, for callers that
 * passed the [Handshake].
 */
object Main {
    @JvmStatic
    fun main(args: Array<String>) {
        // Framework callbacks, such as clipboard changes, arrive on the main looper.
        Looper.prepareMainLooper()
        val engine = Engine(args.single().hexToByteArray())
        thread {
            // Its output goes to engine.log in the work folder, so a stop leaves a trace.
            runCatching { engine.serve() }.onFailure { it.printStackTrace() }
            Runtime.getRuntime().exit(1)
        }
        Looper.loop()
    }
}

private const val SCRCPY_VERSION = "5.0.1"
private const val SCRCPY_MAIN = "com.genymobile.scrcpy.Server"
private const val PACKAGE = "dev.orither"
private const val BUFFER_SIZE = 64 * 1024
private const val CONNECT_ATTEMPTS = 200
private const val CONNECT_DELAY_MS = 25L
private const val TEXTS_SHOWN = 500
/**
 * How long a connection may take to prove it is the app and say what it wants. Any app
 * on the phone can connect to the port, and one that never speaks must not hold a thread.
 */
private const val HELLO_WITHIN_MS = 5_000
/** Connections still proving themselves, at most; more are closed at once. */
private const val UNPROVEN_AT_MOST = 8
/** A pause after accept fails, as when the process runs out of descriptors, before it tries again. */
private const val ACCEPT_AGAIN_MS = 200L
/** How long scrcpy may take to make a display once its channels are connected. */
private const val DISPLAY_WAIT_S = 10L
private val NEW_DISPLAY = Regex("""New display: .* \(id=(\d+)\)""")
/** What scrcpy says when the phone refuses its touches, as Xiaomi's do without "USB debugging (Security settings)". */
private val TOUCH_REFUSED = listOf("INJECT_EVENTS permission", "USB debugging (Security Settings)")
/** Where Xiaomi phones keep "USB debugging (Security settings)", 1 when it is on. Not documented, so only a hint. */
private const val XIAOMI_INPUT_SETTING = "persist.security.adbinput"

private val WORK_DIR = File("/data/local/tmp/orither")
private val LOG = File(WORK_DIR, "capture.log")
/** An update of the app on its way to `pm`, in the shell's own folder, which `pm` can read. */
private val UPDATE = File(WORK_DIR, "update.apk")
/** The largest APK the engine takes. Orither's is well under a tenth of it. */
private const val UPDATE_AT_MOST = 512L * 1024 * 1024

/**
 * A running scrcpy server and the sockets it accepted, waiting to be attached, and
 * the display it made for the capture, if it was asked to make one.
 */
private class Capture(
    val process: Process,
    val channels: MutableMap<Int, LocalSocket>,
    val display: CompletableFuture<Int>,
)

private class Engine(private val secret: ByteArray) {
    private val captures = ConcurrentHashMap<String, Capture>()
    private val unproven = AtomicInteger()

    /** scrcpy said the phone refused its touches. It holds until the phone restarts, which ends the engine. */
    @Volatile private var touchRefused = false

    // Built here because the framework objects behind these need the main looper.
    private val shell = runCatching(ShellContext::create)
    private val clipboard = shell.map(::ClipboardWatch)
    private val tasks = shell.map(::Tasks)
    private val calls = shell.map(::CallAudio)
    private val texts = runCatching { Texts() }

    /** How debugging stood as this engine started, for the app to compare with after it dies. */
    private lateinit var debugging: Debugging

    fun serve() {
        WORK_DIR.mkdirs()
        LOG.delete()
        debugging = Debugging.read()
        shell.onSuccess { context -> thread(isDaemon = true) { endWithTheApp(context) } }
        ServerSocket(Protocol.PORT, 16, InetAddress.getLoopbackAddress()).use { server ->
            while (true) {
                // Running out of descriptors or threads costs one connection, never the engine.
                val client = try {
                    server.accept()
                } catch (failed: IOException) {
                    if (server.isClosed) throw failed
                    Thread.sleep(ACCEPT_AGAIN_MS)
                    continue
                }
                if (unproven.incrementAndGet() > UNPROVEN_AT_MOST) {
                    unproven.decrementAndGet()
                    runCatching { client.close() }
                    continue
                }
                val started = runCatching { thread(isDaemon = true) { runCatching { client.use(::handle) } } }
                if (started.isFailure) {
                    unproven.decrementAndGet()
                    runCatching { client.close() }
                }
            }
        }
    }

    /** Whoever removes the app wants all of it gone: this process, and what it keeps on the phone. */
    private fun endWithTheApp(context: ShellContext) {
        untilRemoved({ context.hasApp(PACKAGE) }) { Thread.sleep(LOOK_EVERY_MS) }
        captures.values.forEach { it.process.destroy() }
        WORK_DIR.deleteRecursively()
        Runtime.getRuntime().exit(0)
    }

    private fun handle(client: Socket) {
        client.tcpNoDelay = true
        client.soTimeout = HELLO_WITHIN_MS
        val request = try {
            if (!Handshake.asEngine(client, secret)) return
            Protocol.read(client.getInputStream())
        } finally {
            unproven.decrementAndGet()
        }
        // Proven: some operations take a while, and some keep the connection while they run.
        client.soTimeout = 0
        val reply = JSONObject()
        val output = client.getOutputStream()
        runCatching {
            when (val op = request.getString("op")) {
                "hello" -> reply.put("version", Protocol.VERSION)
                "debugging" -> reply.put("debugging", debugging.toJson())
                "network" -> Debugging.allowsHere()?.let { reply.put("allowed", it) }
                "watch" -> {
                    // The app holds this open, and learns of the engine's death the moment the
                    // phone closes it, with no polling.
                    Protocol.write(output, reply.put("debugging", debugging.toJson()))
                    runCatching { while (client.getInputStream().read() >= 0) { /* the app sends nothing */ } }
                    return
                }
                "exit" -> {
                    Protocol.write(output, reply)
                    Runtime.getRuntime().exit(0)
                }
                "grant" -> reply.put("failed", grant(request.getJSONArray("commands")))
                "activity" -> {
                    // A capture's session puts the activity on the display the capture made.
                    val on = request.optString("session").takeIf(String::isNotEmpty)
                        ?.let { listOf("--display", "${display(it)}") }.orEmpty()
                    reply.put("started", run(listOf("am", "start") + on + words(request.getJSONArray("arguments"))) == 0)
                }
                "bluetooth" -> reply.put("address", bluetoothAddress())
                "threads" -> reply.put("threads", texts.getOrThrow().threads())
                "texts" -> reply.put("texts", texts.getOrThrow().messages(request.getInt("thread"), request.optInt("limit", TEXTS_SHOWN)))
                "newest-text" -> reply.put("id", texts.getOrThrow().newest())
                "texts-since" -> reply.put("since", texts.getOrThrow().since(request.getLong("after")))
                "clipboard" -> {
                    val watch = clipboard.getOrThrow()
                    Protocol.write(output, reply)
                    watch.follow(client)
                    return
                }
                "read" -> {
                    val content = ProcessBuilder("content", "read", "--uri", request.getString("uri"))
                        .redirectError(File("/dev/null"))
                        .start()
                    Protocol.write(output, reply)
                    content.inputStream.use { copy(it, output) }
                    return
                }
                "capture" -> {
                    capture(client, request) { Protocol.write(output, reply) }
                    return
                }
                "foreground" -> tasks.getOrThrow().front()?.let { reply.put("front", it) }
                "move" -> move(request.getString("session"), request.getInt("task"))
                "shows" -> reply.put("shows", tasks.getOrThrow().isOn(display(request.getString("session")), request.getString("package")))
                "collapse" -> run(listOf("cmd", "statusbar", "collapse"))
                "touch" -> touch(reply)
                "callaudio" -> {
                    val uid = request.optInt("uid", -1)
                    val prepared = calls.getOrThrow().let { if (uid >= 0) it.app(uid) else it.cellular() }
                    Protocol.write(output, reply)
                    prepared.carry(client)
                    return
                }
                "attach" -> {
                    val socket = take(request.getString("session"), request.getInt("channel"))
                    Protocol.write(output, reply)
                    relay(client, socket)
                    return
                }
                "install" -> {
                    install(client.getInputStream(), request.getLong("size"))
                    // Most likely nobody reads this: installing ended the app that asked.
                    runCatching { Protocol.write(output, reply.put("installed", true)) }
                    restartFromUpdate()
                    return
                }
                else -> error("unknown operation $op")
            }
        }.onFailure { reply.put("error", it.message ?: it.toString()) }
        Protocol.write(output, reply)
    }

    /**
     * Installs the update of this app that follows the request, [size] bytes of APK, as `adb
     * install` would. The app checked it first: Orither, signed with its own key, and no older.
     * Android checks the key again, and refuses an older version by itself.
     */
    private fun install(input: InputStream, size: Long) {
        require(size in 1..UPDATE_AT_MOST) { "an update of $size bytes" }
        UPDATE.outputStream().use { file ->
            val buffer = ByteArray(BUFFER_SIZE)
            var left = size
            while (left > 0) {
                val read = input.read(buffer, 0, minOf(buffer.size.toLong(), left).toInt())
                check(read >= 0) { "the update was cut short" }
                file.write(buffer, 0, read)
                left -= read
            }
        }
        try {
            val (status, said) = output(listOf("pm", "install", "-r", UPDATE.path))
            check(status == 0 && "Success" in said) { said.trim().take(500) }
        } finally {
            UPDATE.delete()
        }
    }

    /**
     * Starts the engine of the version just installed, the way a computer starts it over adb, which
     * ends this one: its own APK is gone, and the new app may speak a newer protocol. The secret
     * stays, so the app needs nothing from a computer to reach the new engine.
     */
    private fun restartFromUpdate() {
        val (_, said) = output(listOf("pm", "path", PACKAGE))
        val apk = said.lines().firstNotNullOfOrNull { it.trim().removePrefix("package:").takeIf { path -> path.endsWith("base.apk") } }
            ?: return
        val engine = Main::class.java.name.removeSuffix(".Main")
        // As the app's launch command: the class name split by a variable, so that `pkill` ends
        // this engine and not the shell that runs it.
        val launch = "E=$engine; pkill -f \"\$E[.]Main\"; CLASSPATH=$apk setsid nohup app_process / \$E.Main " +
            "${secret.toHexString()} >$WORK_DIR/engine.log 2>&1 &"
        ProcessBuilder("sh", "-c", launch).redirectErrorStream(true).redirectOutput(File("/dev/null")).start()
    }

    /** Runs permission commands for this app and returns the ones that failed. */
    private fun grant(commands: JSONArray): JSONArray {
        val failed = JSONArray()
        for (index in 0 until commands.length()) {
            val command = words(commands.getJSONArray(index))
            check(command.any { PACKAGE in it }) { "not about this app" }
            if (run(command) != 0) failed.put(command.joinToString(" "))
        }
        return failed
    }

    private fun words(list: JSONArray): List<String> = List(list.length(), list::getString)

    /** Runs a command to its end and returns its exit status. */
    private fun run(command: List<String>): Int = output(command).first

    /** Runs a command to its end and returns its exit status and what it said. */
    private fun output(command: List<String>): Pair<Int, String> =
        ProcessBuilder(command).redirectErrorStream(true).start().run {
            val said = inputStream.bufferedReader().readText()
            waitFor() to said
        }

    private fun bluetoothAddress(): String {
        val settings = ProcessBuilder("settings", "get", "secure", "bluetooth_address")
            .redirectError(File("/dev/null"))
            .start()
        return settings.inputStream.bufferedReader().use { it.readText().trim() }
    }

    /**
     * Runs scrcpy for as long as the app holds [client], and returns once it is gone: whatever becomes
     * of the app, or of what it wanted this for, nothing goes on capturing for nobody. It connects to
     * scrcpy's channels in the order scrcpy accepts them, and then says that it has [begun].
     */
    private fun capture(client: Socket, request: JSONObject, begun: () -> Unit) {
        val id = request.getString("session")
        val options = request.getJSONArray("options")
        val jar = File(WORK_DIR, "$id.jar")
        ZipFile(request.getString("apk")).use { zip ->
            val entry = zip.getEntry("assets/${Protocol.SCRCPY_ASSET}")
            zip.getInputStream(entry).use { input -> jar.outputStream().use(input::copyTo) }
        }
        val command = listOf("app_process", "/", SCRCPY_MAIN, SCRCPY_VERSION, "scid=$id", "tunnel_forward=true", "send_dummy_byte=false") +
            List(options.length(), options::getString)
        val process = ProcessBuilder(command)
            .apply { environment()["CLASSPATH"] = jar.path }
            .redirectErrorStream(true)
            .start()
        val display = CompletableFuture<Int>()
        val channels = ConcurrentHashMap<Int, LocalSocket>()
        thread(isDaemon = true) { runCatching { follow(process.inputStream, display) } }
        thread(isDaemon = true) {
            runCatching { while (client.getInputStream().read() >= 0) { /* the app sends nothing */ } }
            process.destroy()
        }
        try {
            repeat(request.getInt("channels")) { index -> channels[index] = connect("scrcpy_$id", process) }
            captures[id] = Capture(process, channels, display)
            begun()
            process.waitFor()
        } finally {
            process.destroy()
            process.waitFor()
            display.completeExceptionally(IllegalStateException("the capture ended without a display"))
            captures.remove(id)
            channels.values.forEach { runCatching { it.close() } }
            jar.delete()
        }
    }

    /**
     * Whether the phone takes touches from a computer: refused once scrcpy said so, and
     * the setting Xiaomi phones need, which can say so before any touch.
     */
    private fun touch(reply: JSONObject) {
        val property = { name: String -> output(listOf("getprop", name)).second.trim() }
        val maker = listOf("ro.product.manufacturer", "ro.product.brand").map { property(it).lowercase() }
        reply.put("refused", touchRefused)
        reply.put("xiaomi", maker.any { it in setOf("xiaomi", "redmi", "poco") })
        reply.put("setting", property(XIAOMI_INPUT_SETTING))
    }

    /** Copies what scrcpy says to the log, picking out the id of the display it makes. */
    private fun follow(output: InputStream, display: CompletableFuture<Int>) {
        FileOutputStream(LOG, true).bufferedWriter().use { log ->
            output.bufferedReader().forEachLine { line ->
                NEW_DISPLAY.find(line)?.let { display.complete(it.groupValues[1].toInt()) }
                if (TOUCH_REFUSED.any { it in line }) touchRefused = true
                log.appendLine(line)
                log.flush()
            }
        }
    }

    /**
     * Puts a task that is already running onto the display of a capture, as it is.
     * The app keeps its process and its place, and only adapts to the new screen.
     */
    private fun move(session: String, task: Int) {
        val (status, said) = output(listOf("am", "display", "move-stack", "$task", "${display(session)}"))
        check(status == 0) {
            val lines = said.lineSequence().map(String::trim).filter(String::isNotEmpty)
            lines.firstOrNull { "Exception:" in it } ?: lines.firstOrNull() ?: "the app did not move"
        }
    }

    /** The display a capture made, once scrcpy has made it. */
    private fun display(session: String): Int {
        val capture = captures[session] ?: error("no capture $session")
        return runCatching { capture.display.get(DISPLAY_WAIT_S, TimeUnit.SECONDS) }
            .getOrElse { error("the capture made no display for the app") }
    }

    private fun connect(name: String, process: Process): LocalSocket {
        repeat(CONNECT_ATTEMPTS) {
            check(process.isAlive) { "the capture ended as it started" }
            val socket = LocalSocket()
            try {
                socket.connect(LocalSocketAddress(name, LocalSocketAddress.Namespace.ABSTRACT))
                return socket
            } catch (_: java.io.IOException) {
                socket.close()
                Thread.sleep(CONNECT_DELAY_MS)
            }
        }
        error("the capture did not start")
    }

    private fun take(session: String, channel: Int): LocalSocket =
        captures[session]?.channels?.remove(channel) ?: error("no channel $channel in $session")

    /** Carries bytes between the app and scrcpy until either side hangs up. */
    private fun relay(client: Socket, socket: LocalSocket) {
        socket.use {
            val incoming = thread(isDaemon = true) {
                runCatching { copy(client.getInputStream(), socket.outputStream) }
                runCatching { socket.shutdownOutput() }
            }
            runCatching { copy(socket.inputStream, client.getOutputStream()) }
            runCatching { client.shutdownOutput() }
            incoming.join()
        }
    }

    private fun copy(input: java.io.InputStream, output: java.io.OutputStream) {
        val buffer = ByteArray(BUFFER_SIZE)
        while (true) {
            val count = input.read(buffer)
            if (count < 0) return
            output.write(buffer, 0, count)
            output.flush()
        }
    }
}
