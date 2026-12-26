package dev.orither.feature.gallery

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.media.ThumbnailUtils
import android.util.Size
import dev.orither.link.LinkStream
import java.io.File
import java.io.IOException
import kotlin.math.max
import kotlin.math.roundToInt

private const val SMALL_QUALITY = 80
private const val LARGE_QUALITY = 92

/** Sends a small picture, for a list. */
internal fun LinkStream.sendSmall(picture: Bitmap) = send { picture.compress(Bitmap.CompressFormat.JPEG, SMALL_QUALITY, it) }

/**
 * Sends a picture that the computer cannot show itself, such as HEIC or a camera's raw one, as a
 * JPEG whose longer side has at most [most] dots.
 */
internal fun LinkStream.sendShowable(source: ImageDecoder.Source, most: Int) {
    val picture = ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        // One in the graphics memory cannot be compressed.
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        val (width, height) = fitted(info.size.width, info.size.height, most)
        decoder.setTargetSize(width, height)
    }
    send { picture.compress(Bitmap.CompressFormat.JPEG, LARGE_QUALITY, it) }
}

/** The size of a picture whose longer side is to have at most [most] dots. */
internal fun fitted(width: Int, height: Int, most: Int): Pair<Int, Int> {
    val longer = max(width, height)
    if (longer <= most) return width to height
    val scale = most.toDouble() / longer
    return max(1, (width * scale).roundToInt()) to max(1, (height * scale).roundToInt())
}

/** What a file looks like: the picture, a frame of the video, or what is on the record. */
internal fun lookOf(file: File, mime: String?, size: Int): Bitmap = when (mime?.substringBefore('/')) {
    "image" -> ThumbnailUtils.createImageThumbnail(file, Size(size, size), null)
    "video" -> ThumbnailUtils.createVideoThumbnail(file, Size(size, size), null)
    "audio" -> ThumbnailUtils.createAudioThumbnail(file, Size(size, size), null)
    else -> throw IOException("${file.name} has no picture")
}
