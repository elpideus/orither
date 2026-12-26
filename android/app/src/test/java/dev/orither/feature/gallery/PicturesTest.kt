package dev.orither.feature.gallery

import kotlin.test.Test
import kotlin.test.assertEquals

class PicturesTest {
    @Test
    fun aPictureIsMadeSmallerAndNeverLarger() {
        assertEquals(4096 to 3072, fitted(8192, 6144, 4096))
        assertEquals(3072 to 4096, fitted(6144, 8192, 4096))
        assertEquals(800 to 600, fitted(800, 600, 4096))
        // A long screenshot keeps at least a line of dots.
        assertEquals(1 to 4096, fitted(1, 90_000, 4096))
    }
}
