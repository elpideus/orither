package dev.orither.feature.devices

import android.app.UiAutomation
import android.os.SystemClock
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.Test

/** What the phone at hand says of itself. */
class PhoneLookOnThisPhoneTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private fun look() = runBlocking { phoneLook(instrumentation.targetContext) }

    @Test
    fun aPhoneLooksTheSameHoweverItIsTurned() {
        val rotation = instrumentation.uiAutomation
        try {
            val each = listOf(UiAutomation.ROTATION_FREEZE_0, UiAutomation.ROTATION_FREEZE_90, UiAutomation.ROTATION_FREEZE_270).map {
                rotation.setRotation(it)
                SystemClock.sleep(1_500)
                look()
            }
            Log.i("Orither", "this phone is ${Json.encodeToString(each.first())}")
            each.forEach { assertEquals(each.first(), it) }
            val screen = assertNotNull(each.first().screen)
            assertTrue(screen.width > 0 && screen.height > 0 && screen.corner >= 0)
        } finally {
            rotation.setRotation(UiAutomation.ROTATION_UNFREEZE)
        }
    }
}
