package dev.orither.feature.devices

import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Path
import android.graphics.PathMeasure
import android.graphics.Rect
import android.graphics.RectF
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.display.DisplayManager
import android.os.Build
import android.util.DisplayMetrics
import android.view.Display
import android.view.RoundedCorner
import android.view.Surface
import androidx.core.content.edit
import dev.orither.feature.system.OF_NO_PHONE
import dev.orither.feature.system.isAName
import dev.orither.feature.system.soldAs
import dev.orither.feature.system.words
import kotlin.coroutines.resume
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/**
 * What this phone is and how it is built, for a computer to draw it. Every phone of one model says the
 * same: nothing here tells one of them from another. [model] is the name it is sold as, or [code] where
 * it has none, and [code] is its maker's own for it.
 */
@Serializable
internal data class PhoneLook(val maker: String, val brand: String, val model: String, val code: String, val form: PhoneForm, val screen: PhoneScreen?)

@Serializable
internal enum class PhoneForm {
    @SerialName("phone") PHONE,

    /** One that folds shut to half its height. */
    @SerialName("flip") FLIP,

    /** One that opens like a book. */
    @SerialName("fold") FOLD,
    @SerialName("tablet") TABLET,
}

/** The screen as the phone is held by itself, in pixels, with its size in millimetres where that is known, and its corners' radius. */
@Serializable
internal data class PhoneScreen(val width: Int, val height: Int, val mm: List<Float>?, val corner: Float, val cut: Cut?) {
    val ratio: Float get() = max(width, height).toFloat() / min(width, height)

    /** From corner to corner, in inches. */
    val inches: Float? get() = mm?.let { (wide, high) -> hypot(wide, high) / MM_PER_INCH }
}

/** Where the camera looks through the screen, or the bay it has in its top edge. */
@Serializable
internal data class Cut(val kind: Kind, val x: Float, val y: Float, val width: Float, val height: Float) {
    @Serializable
    enum class Kind {
        @SerialName("hole") HOLE,
        @SerialName("pill") PILL,
        @SerialName("drop") DROP,
        @SerialName("notch") NOTCH,
    }
}

private const val MM_PER_INCH = 25.4f

/** Makers' names as people write them, by how phones do. The same as on the computer, in `brands.ts`. */
private val BRANDS = listOf(
    "Samsung", "Xiaomi", "Redmi", "POCO", "Google", "OnePlus", "OPPO", "vivo", "iQOO", "realme", "Honor", "Huawei", "Motorola", "Nothing", "CMF",
    "Sony", "ASUS", "Fairphone", "Nokia", "HMD", "Lenovo", "TECNO", "Infinix", "itel", "ZTE", "nubia", "TCL", "LG", "HTC", "Meizu", "Sharp", "BlackBerry",
).associateBy { it.lowercase() } + mapOf("mi" to "Xiaomi", "moto" to "Motorola", "lge" to "LG", "hihonor" to "Honor", "hmd global" to "HMD", "tecno mobile" to "TECNO", "sony ericsson" to "Sony")

/** What a build says that nobody filled in, or that is Android's own. */
private val NOTHING = setOf("", "unknown", "generic", "android", "aosp", "null", "none", "default", "o.e.m.", "to be filled by o.e.m.")

private fun said(value: String) = value.trim().takeUnless { it.lowercase() in NOTHING }.orEmpty()

/** [name] as people write it, whatever a phone does: "SAMSUNG" is Samsung, and one nobody knows here keeps its own way. */
internal fun written(name: String): String = said(name).let { BRANDS[it.lowercase()] ?: it.replaceFirstChar(Char::uppercase) }

/**
 * The brand people know the phone by. Some phones say only whose it is and have the brand in their
 * [model]: Xiaomi's "Redmi Note 4" is a Redmi.
 */
internal fun brandOf(brand: String, maker: String, model: String): String {
    val first = model.trim().split(' ', '-', '_').first().lowercase()
    val second = model.trim().split(' ').getOrNull(1)?.lowercase()
    // "Xiaomi Redmi Note 13" says both, and the second is the brand.
    val inModel = BRANDS[second].takeIf { BRANDS[first] != null } ?: BRANDS[first]
    return inModel ?: written(brand).ifEmpty { written(maker) }
}

/** The model as people know it, or its code where that is all there is, and empty where even that says nothing. */
internal fun modelOf(soldAs: List<String>, model: String, brand: String): String {
    val name = soldAs.map(::said).firstOrNull(::isAName) ?: said(model)
    if (name.isEmpty() || words(name).any { it in OF_NO_PHONE }) return ""
    val rest = name.split(' ')
    val whose = BRANDS[rest.first().lowercase()] ?: return name
    return when {
        rest.size == 1 -> name
        // Whose brand it is comes before the brand itself.
        whose != brand && BRANDS[rest[1].lowercase()] == brand -> rest.drop(1).joinToString(" ")
        // In a maker's capitals, which are its sign and not its name.
        whose == brand && rest.first() == brand.uppercase() -> (listOf(brand) + rest.drop(1)).joinToString(" ")
        else -> name
    }
}

/** A box in the screen as it is turned now, by [rotation], in the screen as the phone is held by itself. [width] and [height] are of the turned one. */
internal fun upright(box: Box, rotation: Int, width: Int, height: Int): Box = when (rotation) {
    Surface.ROTATION_90 -> Box(height - box.bottom, box.left, height - box.top, box.right)
    Surface.ROTATION_180 -> Box(width - box.right, height - box.bottom, width - box.left, height - box.top)
    Surface.ROTATION_270 -> Box(box.top, width - box.right, box.bottom, width - box.left)
    else -> box
}

internal data class Box(val left: Float, val top: Float, val right: Float, val bottom: Float) {
    val width: Float get() = right - left
    val height: Float get() = bottom - top
}

/**
 * What a cut-out of the screen is. [box] is round its outline where the phone gives that, and else reaches
 * from the screen's edge to where its content is clear of it: a hole then hangs from that box's lower end.
 */
internal fun cutOf(box: Box, screen: Int): Cut? {
    val (width, height) = box.width to box.height
    if (width <= 0 || height <= 0 || width > screen) return null
    // No edge of the screen but the upper one is drawn with something in it.
    if (box.top > screen) return null
    val hangs = box.top < 1
    return when {
        !hangs && width > height * 1.6f -> Cut(Cut.Kind.PILL, box.left, box.top, width, height)
        !hangs -> min(width, height).let { Cut(Cut.Kind.HOLE, box.left + (width - it) / 2, box.top + (height - it) / 2, it, it) }
        width <= height * 1.1f -> Cut(Cut.Kind.HOLE, box.left, box.bottom - width, width, width)
        width < screen * 0.2f -> Cut(Cut.Kind.DROP, box.left, 0f, width, height)
        else -> Cut(Cut.Kind.NOTCH, box.left, 0f, width, height)
    }
}

/** The screen's size in millimetres, unless what the phone says of it cannot be: some say any number. */
internal fun millimetres(width: Int, height: Int, xdpi: Float, ydpi: Float): List<Float>? {
    if (width <= 0 || height <= 0 || !(xdpi > 0) || !(ydpi > 0) || xdpi / ydpi !in 0.8f..1.25f) return null
    val size = listOf(width / xdpi, height / ydpi).map { it * MM_PER_INCH }
    return size.takeIf { (wide, high) -> hypot(wide, high) / MM_PER_INCH in 2.5f..20f }
}

/**
 * How a phone that folds does it, and whether [screen] is the large one inside. [angle] is that of its hinge,
 * where the phone says it. Its outer screen is as tall as that of any phone.
 */
internal fun foldedForm(screen: PhoneScreen, angle: Float?): Pair<PhoneForm, Boolean> = when {
    screen.ratio < 1.5f -> PhoneForm.FOLD to true
    // One that folds shut to half its height shows no app of ours on the small screen it then has.
    angle != null && angle < 30 -> PhoneForm.FOLD to false
    angle == null && (screen.inches ?: 0f) < 6.55f -> PhoneForm.FOLD to false
    else -> PhoneForm.FLIP to true
}

/** What to tell computers about this phone. */
internal suspend fun phoneLook(context: Context): PhoneLook {
    val names = soldAs()
    val brand = brandOf(Build.BRAND, Build.MANUFACTURER, names.map(::said).firstOrNull(::isAName) ?: Build.MODEL)
    val screen = runCatching { screenOf(context) }.getOrNull()
    val (form, shown) = formOf(context, screen)
    return PhoneLook(written(Build.MANUFACTURER), brand, modelOf(names, Build.MODEL, brand), modelOf(emptyList(), Build.MODEL, brand), form, shown)
}

/** A foldable is drawn open, also when it is asked while it is shut: it is remembered how it was. */
private suspend fun formOf(context: Context, screen: PhoneScreen?): Pair<PhoneForm, PhoneScreen?> {
    screen ?: return PhoneForm.PHONE to null
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || !context.packageManager.hasSystemFeature(PackageManager.FEATURE_SENSOR_HINGE_ANGLE)) {
        return (if (isTablet(screen)) PhoneForm.TABLET else PhoneForm.PHONE) to screen
    }
    val memory = context.getSharedPreferences("look", Context.MODE_PRIVATE)
    val (form, open) = foldedForm(screen, hingeAngle(context))
    if (open) {
        memory.edit { putString("open", Json.encodeToString(screen)) }
        return form to screen
    }
    val before = memory.getString("open", null)?.let { runCatching { Json.decodeFromString<PhoneScreen>(it) }.getOrNull() }
    return (if (before != null && before.ratio >= 1.5f) PhoneForm.FLIP else form) to before
}

/** By its real size: a person may set everything on a phone's screen so small that Android takes it for a tablet's. */
internal fun isTablet(screen: PhoneScreen): Boolean = screen.inches?.let { it >= 7 && screen.ratio < 1.9f } ?: (screen.ratio < 1.7f)

/** The hinge says where it is as soon as one listens. */
private suspend fun hingeAngle(context: Context): Float? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
    val sensors = context.getSystemService(SensorManager::class.java)
    val hinge = sensors.getDefaultSensor(Sensor.TYPE_HINGE_ANGLE) ?: return null
    return withTimeoutOrNull(HINGE_WITHIN_MS) {
        suspendCancellableCoroutine { said ->
            val listener = object : SensorEventListener {
                override fun onSensorChanged(event: SensorEvent) {
                    sensors.unregisterListener(this)
                    if (said.isActive) said.resume(event.values[0])
                }

                override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
            }
            said.invokeOnCancellation { sensors.unregisterListener(listener) }
            if (!sensors.registerListener(listener, hinge, SensorManager.SENSOR_DELAY_FASTEST)) said.resume(null)
        }
    }
}

private const val HINGE_WITHIN_MS = 400L

private fun screenOf(context: Context): PhoneScreen? {
    val display = context.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY) ?: return null
    @Suppress("DEPRECATION")
    val metrics = DisplayMetrics().also(display::getRealMetrics)
    val turned = display.rotation == Surface.ROTATION_90 || display.rotation == Surface.ROTATION_270
    val (width, height) = metrics.run { if (turned) heightPixels to widthPixels else widthPixels to heightPixels }
    if (width <= 0 || height <= 0) return null
    // The mode is of the glass itself, as the dots per inch are: a person may have set fewer pixels.
    val mm = display.mode.run { millimetres(physicalWidth, physicalHeight, metrics.xdpi, metrics.ydpi) }
    val cut = cutOut(display)?.let { cutOf(upright(it, display.rotation, metrics.widthPixels, metrics.heightPixels), width) }
    return PhoneScreen(width, height, mm, cornerOf(display), cut)
}

private fun cornerOf(display: Display): Float {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        val corners = listOf(RoundedCorner.POSITION_TOP_LEFT, RoundedCorner.POSITION_TOP_RIGHT, RoundedCorner.POSITION_BOTTOM_LEFT)
        return corners.maxOf { display.getRoundedCorner(it)?.radius ?: 0 }.toFloat()
    }
    // What Android itself goes by before it says so to apps.
    val system = android.content.res.Resources.getSystem()
    @android.annotation.SuppressLint("DiscouragedApi")
    val id = system.getIdentifier("rounded_corner_radius", "dimen", "android")
    return if (id == 0) 0f else runCatching { system.getDimension(id) }.getOrDefault(0f)
}

/** The largest cut-out at the screen's top, by its outline where Android has that. */
private fun cutOut(display: Display): Box? {
    val cutout = display.cutout ?: return null
    val drawn = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) cutout.cutoutPath?.let(::outlines).orEmpty() else emptyList()
    return (drawn.ifEmpty { cutout.boundingRects.map(Rect::toBox) }).maxByOrNull { it.width * it.height }
}

private fun Rect.toBox() = Box(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat())

/** The box round each closed line of [path]: a phone with two cameras has two. */
private fun outlines(path: Path): List<Box> = buildList {
    val line = PathMeasure(path, true)
    val at = FloatArray(2)
    do {
        val box = RectF()
        val length = line.length
        if (length <= 0) continue
        for (step in 0..STEPS) {
            if (!line.getPosTan(length * step / STEPS, at, null)) continue
            if (step == 0) box.set(at[0], at[1], at[0], at[1]) else box.union(at[0], at[1])
        }
        add(Box(box.left, box.top, box.right, box.bottom))
    } while (line.nextContour())
}

private const val STEPS = 64
