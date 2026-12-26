package dev.orither.feature.files

import android.content.Context
import android.content.Intent
import android.graphics.ImageDecoder
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.StatFs
import android.os.storage.StorageManager
import android.provider.Settings
import android.webkit.MimeTypeMap
import androidx.core.net.toUri
import dev.orither.R
import dev.orither.feature.Access
import dev.orither.feature.Feature
import dev.orither.feature.access.FILE_PERMISSIONS
import dev.orither.feature.body
import dev.orither.feature.flag
import dev.orither.feature.gallery.lookOf
import dev.orither.feature.gallery.sendShowable
import dev.orither.feature.gallery.sendSmall
import dev.orither.feature.number
import dev.orither.feature.text
import dev.orither.feature.textOrNull
import dev.orither.link.LinkStream
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

@Serializable
private data class Root(val name: String, val path: String, val free: Long, val total: Long)

@Serializable
private data class Entry(
    val name: String,
    val path: String,
    val folder: Boolean,
    val size: Long,
    val modified: Long,
    val mime: String?,
)

/** How a file is now, for a computer that reads it in parts. */
@Serializable
private data class State(val size: Long, val modified: Long)

/** Whether Orither may look at the phone's files, and where the one sought is. */
@Serializable
private data class Found(val allowed: Boolean, val path: String? = null)

/** The phone's shared storage. Nothing outside the storage volumes is reachable. */
internal class Files(private val context: Context, private val halves: Halves, private val arrivals: Arrivals) : Feature {
    override val id = "files"
    override val access = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        Access.Special(
            R.string.access_files,
            R.string.access_files_about,
            R.drawable.ic_folder,
            isGranted = { Environment.isExternalStorageManager() },
            settings = {
                Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, "package:${it.packageName}".toUri())
            },
            grants = listOf(listOf("appops", "set", "--uid", "dev.orither", "MANAGE_EXTERNAL_STORAGE", "allow")),
        )
    } else {
        Access.Permissions(R.string.access_files, R.string.access_files_about, R.drawable.ic_folder, FILE_PERMISSIONS)
    }

    private val whatsApp = WhatsAppFiles { volumes().map { (_, folder) -> folder } }

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = withContext(Dispatchers.IO) {
        when (method) {
            "roots" -> body(roots())
            "list" -> body(list(reachable(body.text("path"))))
            "about" -> body(present(body).let { State(it.length(), it.lastModified()) })
            "find" -> body(find(body))
            "make" -> JsonPrimitive(make(reachable(body.text("folder")), body.text("name")).path)
            "move" -> JsonPrimitive(move(present(body), reachable(body.text("folder")), body.textOrNull("name")).path)
            "delete" -> {
                delete(reachable(body.text("path")))
                JsonPrimitive(true)
            }
            else -> throw UnsupportedOperationException("files has no method $method")
        }
    }

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        withContext(Dispatchers.IO) {
            when (method) {
                "read" -> stream.send(ParcelFileDescriptor.open(reachable(body.text("path")), ParcelFileDescriptor.MODE_READ_ONLY), body)
                "thumbnail" -> stream.sendSmall(present(body).let { lookOf(it, mime(it), body.number("size")) })
                "picture" -> stream.sendShowable(ImageDecoder.createSource(present(body)), body.number("size"))
                "write" -> {
                    // Only the AI tool that saves files says this, once the person agreed to it.
                    val taken = if (body.flag("replace")) Taken.REPLACE else Taken.NUMBER
                    stream.saveFile(body, taken, halves, arrivals.begin(peer, body)) { reachable(body.text("folder")) }?.let(::scan)
                }
                else -> stream.close()
            }
        }
    }

    private fun scan(file: File) = MediaScannerConnection.scanFile(context, arrayOf(file.path), null, null)

    private fun roots(): List<Root> = volumes().map { (name, folder) ->
        val stats = StatFs(folder.path)
        Root(name, folder.path, stats.availableBytes, stats.totalBytes)
    }

    private fun volumes(): List<Pair<String, File>> {
        val storage = context.getSystemService(StorageManager::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return storage.storageVolumes.mapNotNull { volume -> volume.directory?.let { volume.getDescription(context) to it } }
        }
        // Android 10 does not say where a volume is, but each holds a folder of Orither's own.
        return context.getExternalFilesDirs(null).filterNotNull().mapNotNull { own ->
            val folder = File(own.path.substringBefore("/Android/"))
            storage.getStorageVolume(folder)?.let { it.getDescription(context) to folder }
        }
    }

    private fun list(folder: File): List<Entry> =
        folder.listFiles().orEmpty()
            .filterNot(File::isHidden)
            .sortedWith(compareBy({ !it.isDirectory }, { it.name.lowercase() }))
            .map {
                Entry(
                    name = it.name,
                    path = it.path,
                    folder = it.isDirectory,
                    size = if (it.isDirectory) 0 else it.length(),
                    modified = it.lastModified(),
                    mime = mime(it),
                )
            }

    private fun mime(file: File): String? = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())

    /** The folder [name] in [folder], made if it is not there yet. */
    private fun make(folder: File, name: String): File {
        val made = reachable(within(folder, name).path)
        check(made.isDirectory || made.mkdir()) { "Your phone could not make the folder $name" }
        return made
    }

    /** Puts a file or a folder into another [folder], under the [name] it has or gets, or the next like it that is free. */
    private fun move(from: File, folder: File, name: String?): File {
        val to = moved(from, folder, name ?: from.name)
        scan(from)
        scan(to)
        return to
    }

    /** What [body] is about, if it is still there. */
    private fun present(body: JsonElement): File =
        reachable(body.text("path")).also { check(it.exists()) { "${it.name} is not on your phone any more" } }

    /** The file of a WhatsApp message, for the computer that shows the chat. */
    private suspend fun find(body: JsonElement): Found {
        if (!access.isGranted(context)) return Found(allowed = false)
        val file = whatsApp.find(body.text("kind"), body.text("size").toLong(), body.text("sha256"), body.text("at").toLong())
        return Found(allowed = true, path = file?.path)
    }

    /** Only files and empty folders: a click on the computer never wipes a whole tree. */
    private fun delete(target: File) {
        check(target.delete()) { "This folder still has files in it" }
        scan(target)
    }

    private fun reachable(path: String): File {
        val file = File(path).canonicalFile
        val allowed = roots().any { file.startsWith(File(it.path).canonicalFile) }
        if (!allowed) throw Unsaved(Why.NOT_THERE)
        return file
    }
}
