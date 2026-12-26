package dev.orither.ui

import dev.orither.R
import dev.orither.feature.devices.Form
import dev.orither.feature.devices.Known
import dev.orither.feature.devices.Said
import dev.orither.feature.devices.look
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MarksTest {
    private fun mark(maker: String, form: Form, distribution: String) = markOf(Known(Said(maker, "", form, "", distribution)).look)

    @Test
    fun `a maker is found however it is written`() {
        assertEquals("HP", makerOf("Hewlett-Packard")?.name)
        assertEquals("ASUS", makerOf(" asus ")?.name)
        assertNull(makerOf("Acme"))
        assertNull(makerOf(""))
    }

    @Test
    fun `the list begins with what was typed`() {
        assertEquals("Lenovo", makersLike("le").first().name)
        assertEquals(makers.size, makersLike("").size)
        assertEquals(emptyList<Maker>(), makersLike("Acme"))
    }

    @Test
    fun `a screen shows its maker's sign, and a self-built PC's its system's`() {
        assertEquals(R.drawable.mark_lenovo, mark("Lenovo", Form.LAPTOP, "ubuntu"))
        assertEquals(R.drawable.mark_cachyos, mark("", Form.DESKTOP, "cachyos"))
        assertEquals(R.drawable.mark_debian, mark("Minisforum", Form.MINI, "debian"))
        assertNull(mark("Microsoft", Form.TABLET, "windows"))
        assertNull(mark("", Form.DESKTOP, ""))
    }

    @Test
    fun `a virtual machine shows what runs in it`() {
        assertEquals(R.drawable.mark_debian, mark("QEMU", Form.VIRTUAL, "debian"))
        assertEquals(R.drawable.mark_virtualbox, mark("VirtualBox", Form.VIRTUAL, "windows"))
    }

    /** The files are written shorter elsewhere, as "a1 1 0 011 1", which ends the app as the sign is drawn. */
    @Test
    fun `Android can read every arc of every sign`() {
        val number = Regex("""[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?""")
        val signs = checkNotNull(File("src/main/res/drawable").listFiles { file -> file.name.startsWith("mark_") })
        assertTrue(signs.size > 50)
        for (sign in signs) for ((arc) in Regex("[aA]([^a-df-zA-DF-Z]*)").findAll(sign.readText().substringAfter("pathData=\"").substringBefore('"')).map { it.destructured }) {
            val numbers = number.findAll(arc).map { it.value }.toList()
            assertEquals("${sign.name}: $arc", 0, numbers.size % 7)
            assertTrue("${sign.name}: $arc", numbers.chunked(7).all { it[3] in listOf("0", "1") && it[4] in listOf("0", "1") })
        }
    }

    @Test
    fun `a system goes by its family where it has no sign of its own`() {
        assertEquals(R.drawable.mark_opensuse, systemMark("opensuse-tumbleweed"))
        assertEquals(R.drawable.mark_linux, systemMark("nixos"))
        assertEquals(R.drawable.mark_linux, systemMark("linux"))
        assertNull(systemMark("windows"))
    }
}
