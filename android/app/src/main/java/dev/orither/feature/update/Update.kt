package dev.orither.feature.update

import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.ParcelFileDescriptor
import android.util.Log
import dev.orither.engine.EngineClient
import dev.orither.feature.Feature
import dev.orither.link.Link
import dev.orither.link.LinkStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.json.JSONObject

/**
 * Updates this app from a linked computer, with no cable: the computer sends the APK of its own
 * version on the stream `update/install {size}`, this checks that it is Orither signed with the
 * same key and no older, and the engine installs it as `adb install` would, then starts again
 * from the new version. Installing ends this app, which comes back by itself
 * (`MY_PACKAGE_REPLACED`), so the computer learns that it worked when the phone reconnects with
 * the new version.
 *
 * The phone answers on the stream with one JSON line once it checked the APK, `{"checked":
 * true}` or `{"error": …}`, and another with an error if the install failed. `"helper": false`
 * says the engine does not run and cannot install it, so the computer's adb may, and `"later": true`
 * that another computer is at it. Each computer asks `free` before it begins and before it sends the
 * last byte, since the phone installs once it has all of it.
 */
internal class Update(private val context: Context, private val engine: EngineClient) : Feature {
    override val id = ID
    private val turns = OneAtATime(
        others = { than -> Link.peers.value.filter { it.online && it.id != than }.map { it.id } },
        uses = { Link.call(it, "setup", "in-use") == JsonPrimitive(true) },
    )

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = when (method) {
        "free" -> JsonPrimitive(turns.isFree(peer))
        else -> super.call(method, body, peer)
    }

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        if (method != "install") return stream.close()
        val size = body.jsonObject["size"]?.jsonPrimitive?.long ?: return stream.close()
        val socket = stream.socket()
        withContext(Dispatchers.IO) {
            socket.use {
                turns.run(peer) { install(it, size) } ?: answer(FileOutputStream(it.fileDescriptor), error = "another update is on its way", later = true)
            }
        }
    }

    private suspend fun install(socket: ParcelFileDescriptor, size: Long) {
        val output = FileOutputStream(socket.fileDescriptor)
        val file = File(context.cacheDir, "update.apk")
        try {
            if (size !in 1..LARGEST) return answer(output, error = "an update of $size bytes")
            if (!receive(FileInputStream(socket.fileDescriptor), file, size)) return answer(output, error = "the update was cut short")
            check(file)?.let { return answer(output, error = it) }
            if (!engine.isRunning()) return answer(output, error = NO_ENGINE, helper = false)
            answer(output)
            Log.i(TAG, "installing an update of ${file.length()} bytes")
            // On success this app ends before the engine answers.
            runCatching { engine.install(file) }.onFailure { answer(output, error = it.message ?: it.toString()) }
        } finally {
            file.delete()
        }
    }

    private fun receive(input: FileInputStream, file: File, size: Long): Boolean {
        file.outputStream().use { out ->
            val buffer = ByteArray(BUFFER)
            var left = size
            while (left > 0) {
                val read = input.read(buffer, 0, minOf(buffer.size.toLong(), left).toInt())
                if (read < 0) return false
                out.write(buffer, 0, read)
                left -= read
            }
        }
        return true
    }

    /** What is wrong with [file] as an update of this app, or null when nothing is. */
    private fun check(file: File): String? {
        val packages = context.packageManager
        @Suppress("DEPRECATION")
        val flags = PackageManager.GET_SIGNING_CERTIFICATES
        val theirs = packages.getPackageArchiveInfo(file.path, flags) ?: return "that is not an Android app"
        if (theirs.packageName != context.packageName) return "that is not Orither but ${theirs.packageName}"
        val ours = packages.getPackageInfo(context.packageName, flags)
        if (signers(theirs) != signers(ours)) return "that Orither is signed by someone else, so Android would refuse it"
        if (theirs.longVersionCode < ours.longVersionCode) return "that Orither (${theirs.versionName}) is older than this one (${ours.versionName})"
        return null
    }

    private fun signers(info: PackageInfo): Set<String> =
        info.signingInfo?.apkContentsSigners.orEmpty().map { it.toCharsString() }.toSet()

    private fun answer(output: OutputStream, error: String? = null, helper: Boolean = true, later: Boolean = false) {
        val line = if (error == null) JSONObject().put("checked", true) else JSONObject().put("error", error).put("helper", helper).put("later", later)
        runCatching {
            output.write((line.toString() + "\n").toByteArray())
            output.flush()
        }
        if (error != null) Log.w(TAG, "update refused: $error")
    }

    companion object {
        const val ID = "update"
        private const val TAG = "Orither"
        private const val BUFFER = 64 * 1024
        private const val LARGEST = 512L * 1024 * 1024
        private const val NO_ENGINE = "Orither's helper is not running on the phone, and it is what installs updates."
    }
}
