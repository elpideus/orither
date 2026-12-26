package dev.orither.feature.devices

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import androidx.annotation.StringRes
import androidx.core.graphics.scale
import dev.orither.R
import java.io.IOException
import kotlin.math.max
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Why a picture that was chosen cannot be used, in words. */
internal class NoPicture(@param:StringRes val words: Int) : Exception()

/** The largest a picture to crop is. */
private const val LOOK_SIDE = 1600

/** The side of the square that is kept: three times as large as anything shows it. */
private const val KEPT_SIDE = 480

/** Phones take photos of 200 megapixels. They are made smaller while they are read. */
private const val MOST_PIXELS = 260_000_000L

/** The picture at [uri], upright and small enough to crop. */
internal suspend fun openPicture(resolver: ContentResolver, uri: Uri): Bitmap = withContext(Dispatchers.IO) {
    var begun = false
    try {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri)) { decoder, info, _ ->
            begun = true
            val (width, height) = info.size.run { width to height }
            if (width.toLong() * height > MOST_PIXELS) throw NoPicture(R.string.picture_too_large)
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val longer = max(width, height)
            if (longer > LOOK_SIDE) decoder.setTargetSize(max(1, width * LOOK_SIDE / longer), max(1, height * LOOK_SIDE / longer))
        }
    } catch (_: ImageDecoder.DecodeException) {
        // What cannot even be told to be a picture is none.
        throw NoPicture(if (begun) R.string.picture_broken else R.string.picture_none)
    } catch (_: IOException) {
        throw NoPicture(R.string.picture_gone)
    } catch (_: SecurityException) {
        throw NoPicture(R.string.picture_gone)
    }
}

/** A square of [picture], as small as it is kept. */
internal fun cropped(picture: Bitmap, left: Int, top: Int, side: Int): Bitmap =
    Bitmap.createBitmap(picture, left, top, side, side).let { if (side > KEPT_SIDE) it.scale(KEPT_SIDE, KEPT_SIDE) else it }
