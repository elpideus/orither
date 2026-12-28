package dev.orither.feature.devices

import android.view.Surface
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneLookTest {
    private fun named(brand: String, maker: String, model: String, vararg soldAs: String): Pair<String, String> {
        val name = soldAs.firstOrNull { it.isNotEmpty() } ?: model
        return brandOf(brand, maker, name).let { it to modelOf(soldAs.toList(), model, it) }
    }

    @Test
    fun `phones are known by the brand and the name they are sold as`() {
        assertEquals("Samsung" to "SM-A546B", named("samsung", "samsung", "SM-A546B"))
        assertEquals("Samsung" to "Galaxy A54 5G", named("samsung", "samsung", "SM-A546B", "", "", "Galaxy A54 5G"))
        assertEquals("Google" to "Pixel 8 Pro", named("google", "Google", "Pixel 8 Pro"))
        assertEquals("OnePlus" to "OnePlus 12", named("OnePlus", "OnePlus", "CPH2573", "", "OnePlus 12"))
        assertEquals("Motorola" to "moto g54 5G", named("motorola", "motorola", "moto g54 5G"))
    }

    @Test
    fun `whose brand it is does not stand before it`() {
        assertEquals("Redmi" to "Redmi Note 13", named("Redmi", "Xiaomi", "23129RAA4G", "Redmi Note 13"))
        assertEquals("Redmi" to "Redmi Note 13", named("Xiaomi", "Xiaomi", "23129RAA4G", "Xiaomi Redmi Note 13"))
        assertEquals("POCO" to "POCO F5", named("POCO", "Xiaomi", "23049PCD8G", "POCO F5"))
        assertEquals("Redmi" to "Redmi Note 4", named("xiaomi", "Xiaomi", "Redmi Note 4"))
    }

    @Test
    fun `a brand in capitals is written as people do`() {
        assertEquals("Huawei" to "Huawei P30", named("HUAWEI", "HUAWEI", "ELE-L29", "", "", "HUAWEI P30"))
        assertEquals("Honor" to "Honor 90", named("HONOR", "HONOR", "REA-NX9", "", "", "HONOR 90 5G").let { it.first to it.second.removeSuffix(" 5G") })
        assertEquals("Samsung", written("SAMSUNG"))
        assertEquals("LG", written("lge"))
        assertEquals("vivo", written("VIVO"))
        // Nobody knows this one here: it keeps its way of writing.
        assertEquals("DOOGEE", written("DOOGEE"))
        assertEquals("Blackview", written("blackview"))
    }

    @Test
    fun `what says nothing is left out`() {
        assertEquals("" to "", named("unknown", "unknown", "unknown"))
        assertEquals("" to "", named("", "", ""))
        assertEquals("" to "", named("  Android ", "generic", " "))
        assertEquals("Fairphone" to "FP5", named("Android", "Fairphone", "FP5"))
        // An emulator has no model that a person would know.
        assertEquals("Google" to "", named("google", "Google", "sdk_gphone64_x86_64"))
        assertEquals("Samsung" to "SM-G960F", named("samsung", "samsung", "SM-G960F", "unknown", "UNKNOWN"))
    }

    private val held = Box(500f, 20f, 580f, 100f)

    @Test
    fun `the camera stays where it is however the phone is turned`() {
        assertEquals(held, upright(held, Surface.ROTATION_0, 1080, 2400))
        // Turned to the left, what was at the top is at the left, and its left end is below.
        assertEquals(held, upright(Box(20f, 500f, 100f, 580f), Surface.ROTATION_90, 2400, 1080))
        assertEquals(Box(500f, 20f, 580f, 100f), upright(Box(500f, 2300f, 580f, 2380f), Surface.ROTATION_180, 1080, 2400))
        assertEquals(held, upright(Box(2300f, 500f, 2380f, 580f), Surface.ROTATION_270, 2400, 1080))
    }

    private fun kind(box: Box) = cutOf(box, 1080)?.kind

    @Test
    fun `a camera looks through a hole, a pill, a drop or a notch`() {
        assertEquals(Cut(Cut.Kind.HOLE, 500f, 20f, 80f, 80f), cutOf(held, 1080))
        assertEquals(Cut.Kind.PILL, kind(Box(440f, 30f, 640f, 110f)))
        assertEquals(Cut.Kind.DROP, kind(Box(480f, 0f, 600f, 80f)))
        assertEquals(Cut.Kind.NOTCH, kind(Box(250f, 0f, 830f, 90f)))
    }

    @Test
    fun `a hole that is told by the space above it hangs from its lower end`() {
        assertEquals(Cut(Cut.Kind.HOLE, 500f, 56f, 80f, 80f), cutOf(Box(500f, 0f, 580f, 136f), 1080))
    }

    @Test
    fun `an old phone has none, and nonsense is none either`() {
        assertNull(cutOf(Box(0f, 0f, 0f, 0f), 1080))
        assertNull(cutOf(Box(0f, 0f, 1200f, 90f), 1080))
        // At the lower edge, as some have for their chin.
        assertNull(cutOf(Box(500f, 2300f, 580f, 2400f), 1080))
    }

    @Test
    fun `a screen's size is believed only where it can be`() {
        val (wide, high) = checkNotNull(millimetres(1080, 2400, 409f, 409f))
        assertEquals(67f, wide, 0.5f)
        assertEquals(149f, high, 0.5f)
        assertNull(millimetres(1080, 2400, 0f, 409f))
        assertNull(millimetres(1080, 2400, Float.NaN, 409f))
        assertNull(millimetres(1080, 2400, 160f, 409f))
        assertNull(millimetres(1080, 2400, 40f, 40f))
        assertNull(millimetres(0, 0, 409f, 409f))
    }

    private fun screen(width: Int, height: Int, inches: Float?) =
        PhoneScreen(width, height, inches?.let { it * 25.4f / kotlin.math.hypot(width.toFloat(), height.toFloat()) }?.let { listOf(width * it, height * it) }, 0f, null)

    @Test
    fun `a tablet is one by its size and not by what it is set to`() {
        assertTrue(isTablet(screen(1600, 2560, 11f)))
        assertTrue(isTablet(screen(800, 1280, 8f)))
        assertFalse(isTablet(screen(1440, 3120, 6.8f)))
        // A large phone from before screens were tall.
        assertFalse(isTablet(screen(1080, 1920, 6.4f)))
        assertTrue(isTablet(screen(1200, 1920, null)))
        assertFalse(isTablet(screen(1080, 2400, null)))
    }

    @Test
    fun `a foldable is told by its screen and its hinge`() {
        assertEquals(PhoneForm.FOLD to true, foldedForm(screen(1812, 2176, 7.6f), 170f))
        assertEquals(PhoneForm.FOLD to true, foldedForm(screen(1812, 2176, 7.6f), null))
        // Its outer screen, while it is shut.
        assertEquals(PhoneForm.FOLD to false, foldedForm(screen(904, 2316, 6.2f), 0f))
        assertEquals(PhoneForm.FOLD to false, foldedForm(screen(904, 2316, 6.2f), null))
        assertEquals(PhoneForm.FLIP to true, foldedForm(screen(1080, 2640, 6.7f), 180f))
        assertEquals(PhoneForm.FLIP to true, foldedForm(screen(1080, 2640, 6.7f), null))
    }

    @Test
    fun `it is told in the words the computer reads`() {
        val look = PhoneLook("Xiaomi", "Redmi", "Redmi Note 13", "23129RAA4G", PhoneForm.PHONE, PhoneScreen(1080, 2400, null, 90f, Cut(Cut.Kind.HOLE, 500f, 20f, 80f, 80f)))
        assertEquals(
            """{"maker":"Xiaomi","brand":"Redmi","model":"Redmi Note 13","code":"23129RAA4G","form":"phone","screen":{"width":1080,"height":2400,"mm":null,"corner":90.0,"cut":{"kind":"hole","x":500.0,"y":20.0,"width":80.0,"height":80.0}}}""",
            Json.encodeToString(look),
        )
    }
}
