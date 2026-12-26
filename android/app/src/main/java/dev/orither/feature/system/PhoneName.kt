package dev.orither.feature.system

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import android.provider.Settings

/** Where makers keep the name they sell a phone under. */
private val SOLD_AS = listOf(
    "ro.product.marketname",
    "ro.vendor.oplus.market.name",
    "ro.config.marketing_name",
    "ro.vivo.market.name",
    "ro.asus.product.mkt_name",
    "ro.semc.product.name",
)

/** What this phone is sold as, by each of the places a maker may keep that in. */
internal fun soldAs(): List<String> = SOLD_AS.map(::property)

/** Words of a chip, a cable or an emulator, never of a phone people know. */
internal val OF_NO_PHONE = setOf("sdk", "mtp", "adb", "ptp", "usb", "android")

/** Makers as people write them, and the brands of theirs that a phone may give instead. */
private val MAKERS = mapOf(
    "Xiaomi" to listOf("xiaomi", "redmi", "poco"),
    "Samsung" to listOf("samsung"),
    "OnePlus" to listOf("oneplus"),
    "Realme" to listOf("realme"),
    "Oppo" to listOf("oppo"),
    "Vivo" to listOf("vivo", "iqoo"),
    "Honor" to listOf("honor"),
    "Huawei" to listOf("huawei"),
    "Motorola" to listOf("motorola"),
    "Google" to listOf("google"),
)

/**
 * What computers call this phone: the name it has in its own settings, else the one it is sold
 * under. Computers keep the newest, which each connection brings, so a renamed phone needs no new link.
 */
fun phoneName(context: Context): String = phoneName(
    own = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME).orEmpty(),
    soldAs = soldAs(),
    model = Build.MODEL,
    codes = setOf(Build.MODEL, Build.DEVICE, Build.PRODUCT),
    maker = Build.MANUFACTURER,
)

/**
 * The first of [own], [soldAs] and [model] that people know a phone by, by the rule cable setup
 * goes by on the computer (`usb::is_a_name`), and else its [maker]'s phone. A phone that nobody
 * named has one of its [codes] in its settings; any other word there somebody chose.
 */
internal fun phoneName(own: String, soldAs: List<String>, model: String, codes: Set<String>, maker: String): String {
    val chosen = own.trim().takeIf { name ->
        isAName(name) || name.any(Char::isLetter) && codes.none { it.equals(name, ignoreCase = true) } && words(name).none { it in OF_NO_PHONE }
    }
    val known = MAKERS.entries.firstOrNull { (_, brands) -> brands.any { it in maker.lowercase() } }?.key ?: maker.trim()
    return chosen ?: (soldAs + model).firstOrNull(::isAName) ?: "$known phone".trim()
}

/** Whether people know a phone by [name], as "Galaxy A54 5G", and it is no code, as "SM-A546B". */
internal fun isAName(name: String): Boolean {
    val words = words(name)
    val plain = { word: String -> word != "phone" && word.length > 2 && word.all { it.isLetter() || it in "'’" } }
    return words.size > 1 && words.any(plain) && words.none { it in OF_NO_PHONE }
}

internal fun words(name: String) = name.lowercase().split(' ', '_').filter(String::isNotEmpty)

/** A property of the phone, which only its maker's own apps have a proper way to read. Empty when it is not there or not to be read. */
@SuppressLint("PrivateApi")
private fun property(name: String): String = runCatching {
    Class.forName("android.os.SystemProperties").getMethod("get", String::class.java).invoke(null, name) as String
}.getOrDefault("")
