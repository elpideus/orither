package dev.orither.ui

import kotlin.math.min

/** What is in the middle of a square window over a picture, in parts of its width and height, and how much larger the picture is than what just fills it. The same as `crop.ts` on the computer. */
internal data class View(val x: Float = 0.5f, val y: Float = 0.5f, val zoom: Float = 1f)

internal const val MOST_ZOOM = 6f

/** A picture's size, in pixels. */
internal data class Extent(val width: Int, val height: Int) {
    /** Half the window, in parts of the width and of the height. */
    fun half(zoom: Float): Pair<Float, Float> = (min(width, height) / zoom / 2).let { it / width to it / height }
}

/** The view closest to this one that leaves none of the window empty. */
internal fun View.held(picture: Extent): View {
    val size = zoom.coerceIn(1f, MOST_ZOOM)
    val (halfX, halfY) = picture.half(size)
    return View(x.coerceIn(halfX, maxOf(halfX, 1 - halfX)), y.coerceIn(halfY, maxOf(halfY, 1 - halfY)), size)
}

/** After the picture was moved by so much of the window's side. */
internal fun View.moved(picture: Extent, right: Float, down: Float): View {
    val (halfX, halfY) = picture.half(zoom)
    return copy(x = x - right * 2 * halfX, y = y - down * 2 * halfY).held(picture)
}

/** Enlarged to [to] around a point of the window, told from its middle in parts of its side. That point stays where it is. */
internal fun View.zoomed(picture: Extent, to: Float, right: Float = 0f, down: Float = 0f): View {
    val size = to.coerceIn(1f, MOST_ZOOM)
    val (beforeX, beforeY) = picture.half(zoom)
    val (afterX, afterY) = picture.half(size)
    return View(x + right * 2 * (beforeX - afterX), y + down * 2 * (beforeY - afterY), size).held(picture)
}

/** The square of the picture in the window, in pixels: its left and upper edge, and its side. */
internal fun View.square(picture: Extent): Triple<Int, Int, Int> {
    val side = (min(picture.width, picture.height) / zoom).toInt().coerceAtLeast(1)
    return Triple(
        (x * picture.width - side / 2f).toInt().coerceIn(0, picture.width - side),
        (y * picture.height - side / 2f).toInt().coerceIn(0, picture.height - side),
        side,
    )
}
