package dev.orither.feature.hardware

import android.content.SharedPreferences
import dev.orither.feature.access.What
import java.lang.reflect.Proxy
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class HardwareStopsTest {
    private var saved: Any? = null
    private val files = files()

    /** The app's private files, with only what [HardwareStops] uses of them. */
    private fun files(): SharedPreferences {
        val loader = javaClass.classLoader
        lateinit var editor: SharedPreferences.Editor
        editor = Proxy.newProxyInstance(loader, arrayOf(SharedPreferences.Editor::class.java)) { _, method, arguments ->
            if (method.name == "putStringSet") saved = arguments[1]
            if (method.name == "putStringSet") editor else null
        } as SharedPreferences.Editor
        return Proxy.newProxyInstance(loader, arrayOf(SharedPreferences::class.java)) { _, method, arguments ->
            if (method.name == "edit") editor else saved ?: arguments[1]
        } as SharedPreferences
    }

    @Test
    fun aStopIsForOneComputerAndOneThingAndOutlivesTheApp() {
        HardwareStops(files).add(setOf(Stop("a", What.CAMERA)))
        val later = HardwareStops(files)
        assertTrue(Stop("a", What.CAMERA) in later)
        assertFalse(Stop("a", What.MICROPHONE) in later)
        assertFalse(Stop("b", What.CAMERA) in later)
    }

    @Test
    fun allowedAgainItIsGoneForGood() {
        val stops = HardwareStops(files)
        stops.add(setOf(Stop("a", What.CAMERA), Stop("a", What.MICROPHONE)))
        assertEquals(setOf(Stop("a", What.CAMERA)), stops.lift { it.what == What.CAMERA })
        assertEquals(emptySet(), stops.lift { it.what == What.CAMERA })
        assertEquals(setOf(Stop("a", What.MICROPHONE)), HardwareStops(files).now.value)
    }
}
