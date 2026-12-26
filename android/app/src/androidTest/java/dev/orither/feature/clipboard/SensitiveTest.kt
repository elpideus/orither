package dev.orither.feature.clipboard

import android.content.ClipData
import android.os.PersistableBundle
import androidx.test.platform.app.InstrumentationRegistry
import dev.orither.engine.ClipboardWatch
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Test

class SensitiveTest {
    private val watch = ClipboardWatch(InstrumentationRegistry.getInstrumentation().targetContext)

    private fun copy(mark: Boolean?) = ClipData.newPlainText("test", "a word").apply {
        // The key by its name, as apps wrote it before Android had a constant for it.
        if (mark != null) description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", mark) }
    }

    @Test
    fun aComputerIsToldThatACopyIsSensitive() {
        val told = watch.describe(copy(true))
        assertTrue(told.getBoolean("sensitive"))
        assertEquals("a word", told.getString("text"))
    }

    @Test
    fun anyOtherCopyIsNot() {
        for (mark in listOf(null, false)) assertFalse(watch.describe(copy(mark)).has("sensitive"), "$mark")
    }
}
