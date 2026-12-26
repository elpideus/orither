package dev.orither.feature.gallery

import android.Manifest
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.storage.StorageManager
import android.provider.MediaStore
import android.provider.MediaStore.Files.FileColumns
import android.provider.MediaStore.MediaColumns
import android.util.Size
import dev.orither.R
import dev.orither.feature.Access
import dev.orither.feature.Feature
import dev.orither.feature.Features
import dev.orither.feature.Shown
import dev.orither.feature.access.What
import dev.orither.feature.access.photoPermissions
import dev.orither.feature.body
import dev.orither.feature.bringForward
import dev.orither.feature.files.send
import dev.orither.feature.number
import dev.orither.feature.text
import dev.orither.feature.textOrNull
import dev.orither.link.Link
import dev.orither.link.LinkStream
import java.io.FileNotFoundException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

private const val IMAGE = FileColumns.MEDIA_TYPE_IMAGE
private const val VIDEO = FileColumns.MEDIA_TYPE_VIDEO
private const val NOTIFICATION = 21

/** Android refuses to ask about more. */
private const val ASKED_AT_ONCE = 2_000

private const val MEDIA_ONLY = "${FileColumns.MEDIA_TYPE} IN ($IMAGE, $VIDEO)"

/** [folder] is where it is, as two albums may have one name. */
@Serializable
private data class Album(val id: String, val name: String, val folder: String, val count: Int)

@Serializable
private data class Item(
    val id: String,
    val name: String,
    val date: Long,
    val video: Boolean,
    val width: Int,
    val height: Int,
    val size: Long,
    val mime: String?,
    /** How long a video is, in milliseconds. */
    val lasts: Long?,
)

/** Where the phone asks before it deletes: on its `screen` or in a `notification`. Null when it is done. */
@Serializable
private data class Deleting(val asks: String?)

/** How a picture's or a video's file is now, for a computer that reads it in parts. */
@Serializable
private data class State(val size: Long)

/** The phone's photos and videos, newest first. */
internal class Gallery(private val context: Context) : Feature {
    override val id = "gallery"
    override val access = Access.Permissions(
        R.string.access_photos,
        R.string.access_photos_about,
        R.drawable.ic_image,
        photoPermissions(Build.VERSION.SDK_INT),
    )
    private val resolver: ContentResolver = context.contentResolver
    private val media = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL)

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement = withContext(Dispatchers.IO) {
        when (method) {
            "albums" -> body(albums())
            "about" -> body(State(open(mediaUri(body.text("id"))).use { it.statSize }))
            "items" -> body(items(body.textOrNull("album"), body.number("offset"), body.number("limit")))
            "delete" -> body(Deleting(asks = delete(body.jsonObject.getValue("ids").jsonArray.map { it.jsonPrimitive.content }, peer)?.id))
            else -> throw UnsupportedOperationException("gallery has no method $method")
        }
    }

    override suspend fun stream(method: String, body: JsonElement, stream: LinkStream, peer: String) {
        val uri = mediaUri(body.text("id"))
        withContext(Dispatchers.IO) {
            when (method) {
                "thumbnail" -> {
                    val size = body.number("size")
                    stream.sendSmall(resolver.loadThumbnail(uri, Size(size, size), null))
                }
                "original" -> stream.send(open(uri), body)
                "picture" -> stream.sendShowable(ImageDecoder.createSource(resolver, uri), body.number("size"))
                else -> stream.close()
            }
        }
    }

    private fun open(uri: Uri): ParcelFileDescriptor = try {
        checkNotNull(resolver.openFileDescriptor(uri, "r"))
    } catch (gone: FileNotFoundException) {
        throw IllegalStateException("It is not on your phone any more", gone)
    }

    /**
     * Deletes these where the person lets Orither change files, which counts for photos too. Otherwise Android
     * asks them itself, and this says where. Computers hear of it once they are gone.
     */
    private fun delete(ids: List<String>, peer: String): Shown? {
        if (mayChangeFiles(peer)) {
            val left = ids.count { runCatching { resolver.delete(mediaUri(it), null, null) }.isFailure }
            if (left < ids.size) Link.broadcast(id, CHANGED)
            check(left == 0) { "$left of ${ids.size} could not be deleted" }
            return null
        }
        // Android 10 cannot ask about several.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            val off = What.FILES in Features.switches.offFor(peer)
            error(if (off) "Deleting needs “Files”, which is turned off on the phone." else Features.works.why(What.FILES, "delete photos"))
        }
        check(ids.size <= ASKED_AT_ONCE) { "Your phone asks about $ASKED_AT_ONCE at a time. Select fewer." }
        val computer = Link.peers.value.find { it.id == peer }?.device?.name.orEmpty()
        return bringForward(
            context, AskDeleteActivity.intent(context, ids), NOTIFICATION,
            context.getString(R.string.delete_asked), context.getString(R.string.delete_asked_about, computer),
        )
    }

    private fun mayChangeFiles(peer: String): Boolean = What.FILES !in Features.switches.offFor(peer) &&
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            context.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
        }

    private fun albums(): List<Album> {
        val columns = arrayOf(MediaColumns.BUCKET_ID, MediaColumns.BUCKET_DISPLAY_NAME, MediaColumns.RELATIVE_PATH, MediaColumns.VOLUME_NAME)
        val counts = LinkedHashMap<String, Album>()
        resolver.query(media, columns, MEDIA_ONLY, null, "${MediaColumns.DATE_ADDED} DESC")?.use { rows ->
            while (rows.moveToNext()) {
                val id = rows.getString(0) ?: continue
                val album = counts[id] ?: Album(id, rows.getString(1).orEmpty(), folderOf(rows.getString(2), rows.getString(3)), 0)
                counts[id] = album.copy(count = album.count + 1)
            }
        }
        return counts.values.toList()
    }

    /** A folder as the person knows it, with the memory card's name in front if it is on one. */
    private fun folderOf(path: String?, volume: String?): String {
        val volumes = context.getSystemService(StorageManager::class.java).storageVolumes
        val card = volumes.find { !it.isPrimary && it.uuid.equals(volume, ignoreCase = true) }?.getDescription(context)
        return listOfNotNull(card, path?.trimEnd('/')).joinToString("/")
    }

    private fun items(album: String?, offset: Int, limit: Int): List<Item> {
        val columns = arrayOf(
            MediaColumns._ID, FileColumns.MEDIA_TYPE, MediaColumns.DISPLAY_NAME,
            MediaColumns.DATE_ADDED, MediaColumns.WIDTH, MediaColumns.HEIGHT,
            MediaColumns.SIZE, MediaColumns.MIME_TYPE, MediaColumns.DURATION,
        )
        val query = Bundle().apply {
            putString(ContentResolver.QUERY_ARG_SQL_SELECTION, MEDIA_ONLY + album?.let { " AND ${MediaColumns.BUCKET_ID} = ?" }.orEmpty())
            putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, album?.let { arrayOf(it) })
            putStringArray(ContentResolver.QUERY_ARG_SORT_COLUMNS, arrayOf(MediaColumns.DATE_ADDED))
            putInt(ContentResolver.QUERY_ARG_SORT_DIRECTION, ContentResolver.QUERY_SORT_DIRECTION_DESCENDING)
            putInt(ContentResolver.QUERY_ARG_OFFSET, offset)
            putInt(ContentResolver.QUERY_ARG_LIMIT, limit)
        }
        val rows = resolver.query(media, columns, query, null) ?: return emptyList()
        return rows.use {
            buildList {
                while (it.moveToNext()) {
                    val type = it.getInt(1)
                    add(
                        Item(
                            id = "$type:${it.getLong(0)}",
                            name = it.getString(2).orEmpty(),
                            date = it.getLong(3) * 1000,
                            video = type == VIDEO,
                            width = it.getInt(4),
                            height = it.getInt(5),
                            size = it.getLong(6),
                            mime = it.getString(7),
                            lasts = it.getLong(8).takeIf { type == VIDEO && it > 0 },
                        ),
                    )
                }
            }
        }
    }

    companion object {
        /** Some of the photos may be gone. */
        const val CHANGED = "changed"
    }
}

/** What Android calls the picture or video that a computer knows as [id]. */
internal fun mediaUri(id: String): Uri {
    val (type, row) = id.split(':')
    val collection = if (type.toInt() == VIDEO) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
    return ContentUris.withAppendedId(collection, row.toLong())
}
