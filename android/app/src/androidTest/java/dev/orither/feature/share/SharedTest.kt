package dev.orither.feature.share

import android.content.Intent
import android.net.Uri
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class SharedTest {
    private fun file(authority: String) = Uri.parse("content://$authority/1")
    private fun of(intent: Intent) = shared(intent, "dev.orither")

    @Test
    fun filesCountAndNotTheWordsBesideThem() {
        val both = of(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, file("photos")).putExtra(Intent.EXTRA_TEXT, "Look"))
        assertEquals(listOf(file("photos")), both.files)
        assertNull(both.text)
    }

    @Test
    fun anotherAppCannotHaveOrithersOwnFilesSent() {
        val files = arrayListOf(file("photos"), file("dev.orither.files"), Uri.parse("file:///data/data/dev.orither/files/link/key"))
        assertEquals(listOf(file("photos")), of(Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, files)).files)
    }

    @Test
    fun severalTextsAreOne() {
        assertEquals("one\ntwo", of(Intent(Intent.ACTION_SEND_MULTIPLE).putCharSequenceArrayListExtra(Intent.EXTRA_TEXT, arrayListOf("one", "two"))).text)
    }

    @Test
    fun nothingIsNothing() {
        assertTrue(of(Intent(Intent.ACTION_SEND)).isNothing)
        assertTrue(of(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, " \n")).isNothing)
    }
}
