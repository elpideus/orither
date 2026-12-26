package dev.orither.feature.files

import java.io.File
import java.io.IOException
import java.lang.ref.SoftReference
import java.nio.file.Files as Disk
import java.nio.file.attribute.BasicFileAttributes
import java.security.MessageDigest
import java.time.Instant
import java.time.ZoneId
import java.time.temporal.IsoFields
import kotlin.math.abs
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Where WhatsApp and WhatsApp Business keep what messages carry, and where they did up to Android 10. */
private val PLACES = listOf(
    "Android/media/com.whatsapp/WhatsApp/Media",
    "Android/media/com.whatsapp.w4b/WhatsApp Business/Media",
    "WhatsApp/Media",
    "WhatsApp Business/Media",
)

/** How the folder for each kind of message ends, as in "WhatsApp Images" and "WhatsApp Business Images". */
private val FOLDERS = mapOf(
    "image" to "Images",
    "video" to "Video",
    "gif" to "Animated Gifs",
    "round" to "Video Notes",
    "voice" to "Voice Notes",
    "audio" to "Audio",
    "sticker" to "Stickers",
    "document" to "Documents",
)

private const val FOLDER = -1L

/** A folder that changed less than this many milliseconds ago may hold a file that still grows, which changes no folder. */
private const val SETTLED = 10_000L

/** What was in a folder when it last [changed]: the names, and the size of each file or [FOLDER]. */
private class Listing(val changed: Long, val names: List<String>, val sizes: LongArray)

/**
 * Finds the file of an old message, which WhatsApp's servers no longer have, in WhatsApp's own
 * folders under [volumes]: by its size, and then for certain by its SHA-256.
 */
internal class WhatsAppFiles(private val volumes: () -> List<File>) {
    /** One search at a time: a chat full of old photos asks for many at once. */
    private val turn = Mutex()

    /** Asking the size of each of some 50,000 files takes the phone seconds, so it is done once. */
    private var listed = SoftReference(HashMap<File, Listing>())

    /** The file of a message of this [kind] sent [at], of [size] bytes and with this [sha256] in hexadecimal. */
    suspend fun find(kind: String, size: Long, sha256: String, at: Long): File? = turn.withLock {
        val seen = listed.get() ?: HashMap<File, Listing>().also { listed = SoftReference(it) }
        val week = week(at)
        volumes().flatMap { volume -> PLACES.map(volume::resolve) }
            .flatMap { place -> seen.folders(place) }
            // A video sent as a document is among the documents, so the other folders come after.
            .sortedBy { FOLDERS[kind]?.let(it.name::endsWith) != true }
            .firstNotNullOfOrNull { seen.search(it, size, sha256, week) }
    }

    private fun HashMap<File, Listing>.search(folder: File, size: Long, sha256: String, week: Int): File? {
        val listing = list(folder)
        val same = listing.names.indices.filter { listing.sizes[it] == size }.map { folder.resolve(listing.names[it]) }
        return same.firstOrNull { hash(it) == sha256 }
            ?: folders(folder).sortedBy { abs((weekOf(it.name) ?: week) - week) }
                .firstNotNullOfOrNull { search(it, size, sha256, week) }
    }

    /** The folders in one, without the hidden ones, such as the statuses. */
    private fun HashMap<File, Listing>.folders(folder: File): List<File> {
        val listing = list(folder)
        return listing.names.indices.filter { listing.sizes[it] == FOLDER && !listing.names[it].startsWith(".") }
            .map { folder.resolve(listing.names[it]) }
    }

    private fun HashMap<File, Listing>.list(folder: File): Listing {
        // A file that comes or goes changes the folder it is in.
        val changed = folder.lastModified()
        get(folder)?.takeIf { it.changed == changed }?.let { return it }
        val names = folder.list().orEmpty().toList()
        val sizes = LongArray(names.size) { size(folder.resolve(names[it])) }
        return Listing(changed, names, sizes).also { if (System.currentTimeMillis() - changed > SETTLED) put(folder, it) }
    }

    /** Its size, or [FOLDER], or nothing's size when it just went. */
    private fun size(file: File): Long = try {
        val about = Disk.readAttributes(file.toPath(), BasicFileAttributes::class.java)
        if (about.isDirectory) FOLDER else about.size()
    } catch (_: IOException) {
        Long.MIN_VALUE
    }

    private fun hash(file: File): String? = try {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { from ->
            val buffer = ByteArray(1 shl 16)
            while (true) {
                val read = from.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        digest.digest().joinToString("") { "%02x".format(it) }
    } catch (_: IOException) {
        null
    }
}

/** A week's number, counted on from one year to the next. */
private fun week(year: Int, week: Int) = year * 53 + week

private fun week(at: Long): Int {
    val day = Instant.ofEpochMilli(at).atZone(ZoneId.systemDefault())
    return week(day.get(IsoFields.WEEK_BASED_YEAR), day.get(IsoFields.WEEK_OF_WEEK_BASED_YEAR))
}

/** The week of a folder of voice messages, which WhatsApp names "202551". */
private fun weekOf(name: String): Int? =
    name.takeIf { it.length == 6 }?.toIntOrNull()?.let { week(it / 100, it % 100) }
