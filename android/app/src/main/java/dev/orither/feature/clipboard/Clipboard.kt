package dev.orither.feature.clipboard

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Environment
import androidx.annotation.StringRes
import androidx.core.content.FileProvider
import dev.orither.R
import dev.orither.engine.EngineClient
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.access.What
import dev.orither.feature.files.Arrivals
import dev.orither.feature.files.Halves
import dev.orither.feature.files.Taken
import dev.orither.feature.files.saveFile
import dev.orither.feature.flag
import dev.orither.feature.text
import dev.orither.link.Link
import dev.orither.link.LinkStream
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.json.JSONObject

private const val AUTHORITY = "dev.orither.files"
private const val LABEL = "Orither"
private const val RETRY_MS = 5_000L

/** What came of a tap that sends text to a computer's clipboard, in words with that computer's name. */
internal enum class Handed(@param:StringRes val words: Int) {
    SENT(R.string.clip_sent),
    AWAY(R.string.handoff_offline),

    /** That computer would drop it without a word. */
    UNSHARED(R.string.clip_unshared),

    /** The person turned the clipboard off on this phone, for that computer or for all. */
    KEPT(R.string.clip_kept),
}

/** One clipboard across this phone and each computer, for as long as that computer asks for it. */
internal class Clipboard(
    private val context: Context,
    private val engine: EngineClient,
    private val halves: Halves,
    private val arrivals: Arrivals,
) : Feature {
    override val id = "clipboard"
    private val clipboard = context.getSystemService(ClipboardManager::class.java)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val watchers = ConcurrentHashMap<String, Job>()
    private val incoming = ConcurrentHashMap<String, MutableList<Uri>>()
    private val folder = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).resolve(LABEL)

    private val copies = Copies()

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        "set" -> {
            set(body.text("text"))
            JsonPrimitive(true)
        }
        else -> super.call(method, body, peer)
    }

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        when (method) {
            "follow" -> if (body.flag("on")) follow(peer) else leave(peer)
            "set" -> set(body.text("text"))
        }
    }

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        withContext(Dispatchers.IO) {
            when (method) {
                "read" -> body.text("uri").let { if (copies.mayRead(peer, it)) stream.send(engine.read(it)) else stream.close() }
                "put" -> put(stream, body, peer)
                else -> stream.close()
            }
        }
    }

    override fun disconnected(peer: String) = leave(peer)

    override fun turnedOff(what: What) {
        if (what == What.CLIPBOARD) watchers.keys.forEach(::leave)
    }

    /** Puts [text] on the clipboard of the computer [peer], for a tap on the phone. What is [sensitive] is not listed there. */
    fun send(text: String, peer: String, sensitive: Boolean = false): Handed = when {
        What.CLIPBOARD in Features.switches.offFor(peer) -> Handed.KEPT
        Link.peers.value.none { it.id == peer && it.online } -> Handed.AWAY
        !watchers.containsKey(peer) -> Handed.UNSHARED
        runCatching { Link.notify(peer, id, "changed", copy(text, sensitive)) }.isFailure -> Handed.AWAY
        else -> Handed.SENT
    }

    private fun copy(text: String, sensitive: Boolean) = buildJsonObject {
        put("text", text)
        put("sensitive", sensitive)
    }

    /** [peer] no longer hears what is copied here. */
    fun leave(peer: String) {
        watchers.remove(peer)?.cancel()
        copies.left(peer)
    }

    /** A computer asks again whenever something about this phone changed, and goes on as it was. */
    private fun follow(peer: String) {
        if (watchers[peer]?.isActive == true) return
        watchers[peer] = scope.launch {
            while (isActive) {
                runCatching { engine.followClipboard { report(peer, it) } }
                delay(RETRY_MS)
            }
        }
    }

    private fun report(peer: String, change: JSONObject) {
        val text = change.optString("text").takeIf { change.has("text") }
        val files = change.getJSONArray("files").let { list ->
            List(list.length()) { list.getJSONObject(it).getString("uri") }.toSet()
        }
        val message = change.toString()
        if (copies.goesTo(peer, message, text, files)) Link.notify(peer, id, "changed", Json.parseToJsonElement(message))
    }

    private fun set(text: String) {
        copies.came(text)
        clipboard.setPrimaryClip(ClipData.newPlainText(LABEL, text))
    }

    /** Files land in Downloads, where they stay useful after the clipboard moves on. */
    private suspend fun put(stream: LinkStream, body: JsonElement, peer: String) {
        val batch = body.text("batch")
        val saved = stream.saveFile(body, Taken.REUSE, halves, arrivals.begin(peer, body)) { folder.also(File::mkdirs) }
        if (saved == null) {
            // Only all of them are what was copied.
            incoming.remove(batch)
            return
        }
        MediaScannerConnection.scanFile(context, arrayOf(saved.path), null, null)

        val files = incoming.getOrPut(batch) { mutableListOf() }
        files += FileProvider.getUriForFile(context, AUTHORITY, saved)
        if (body.flag("last")) {
            incoming.remove(batch)
            setFiles(files)
        }
    }

    private fun setFiles(files: List<Uri>) {
        copies.came(files.mapTo(HashSet(), Uri::toString))
        val clip = ClipData.newUri(context.contentResolver, LABEL, files.first())
        files.drop(1).forEach { clip.addItem(ClipData.Item(it)) }
        clipboard.setPrimaryClip(clip)
    }
}
