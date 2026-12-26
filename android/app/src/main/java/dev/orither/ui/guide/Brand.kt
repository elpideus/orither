package dev.orither.ui.guide

import android.os.Build
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/**
 * Whose settings this phone has: each maker names and draws the same switches in its own way.
 * [accent] is what a switch that is on looks like there, or null where it takes the phone's own colours.
 */
internal enum class Brand(private vararg val makers: String, val accent: Color? = null) {
    XIAOMI("xiaomi", "redmi", "poco", "blackshark", accent = Color(0xFF3482FF)),
    SAMSUNG("samsung", accent = Color(0xFF387AFF)),
    OPPO("oppo", "realme", "oneplus", accent = Color(0xFF0066FF)),
    VIVO("vivo", "iqoo", accent = Color(0xFF456FFF)),
    HUAWEI("huawei", accent = Color(0xFF0A59F7)),
    HONOR("honor", accent = Color(0xFF256FFF)),

    /** Google's own settings, which most other makers leave as they are. */
    STOCK,
    ;

    /** The makers that end apps in the background unless the person says otherwise. */
    val endsApps: Boolean get() = this != STOCK && this != SAMSUNG

    /** The makers whose list of apps has a switch for the phone deciding by itself: that one goes off. */
    val managesApps: Boolean get() = this == HUAWEI || this == HONOR

    companion object {
        val phone: Brand by lazy { of(Build.MANUFACTURER) }

        fun of(maker: String): Brand = entries.firstOrNull { maker.lowercase() in it.makers } ?: STOCK
    }
}

internal val LocalBrand = staticCompositionLocalOf { Brand.phone }
