package dev.orither.feature.devices

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ComputersTest {
    private val said = Said("Lenovo", "ThinkPad T14 Gen 5", Form.LAPTOP, "Ubuntu 26.04", "ubuntu")

    @Test
    fun `a computer is what it says until the person says otherwise`() {
        assertEquals(Form.LAPTOP, Known(said).look.form)
        assertEquals("Lenovo", Known(said).look.maker)
        val mine = Known(said, Chosen(maker = "Framework", form = Form.MINI, colour = Colour.ROSE)).look
        assertEquals("Framework", mine.maker)
        assertEquals(Form.MINI, mine.form)
        assertEquals("ThinkPad T14 Gen 5", mine.model)
        // One that has said nothing is drawn as any computer.
        assertEquals(Form.DESKTOP, Known().look.form)
    }

    @Test
    fun `only what is another thing than the computer says is kept`() {
        val asItWas = Chosen("Work laptop", "Lenovo", "ThinkPad T14 Gen 5", Form.LAPTOP)
        assertEquals(Chosen(), asItWas.beside("Work laptop", said))
        assertEquals(Chosen(), asItWas.copy(name = "  ", maker = "").beside("Work laptop", said))
        assertEquals(Chosen(name = "Upstairs"), asItWas.copy(name = "  Upstairs ").beside("Work laptop", said))
        assertEquals(Chosen(name = "Up here", colour = Colour.TEAL), asItWas.copy(name = "Up\n here", colour = Colour.TEAL).beside("Work laptop", said))
        assertEquals(Chosen(), Chosen(form = Form.DESKTOP).beside("Work laptop", null))
        assertEquals(LONGEST, Chosen(name = "n".repeat(500)).beside("Work laptop", said).name?.length)
    }

    @Test
    fun `what it is does not repeat its name`() {
        assertEquals("Lenovo ThinkPad T14 Gen 5", Known(said).look.besides("Work laptop"))
        assertEquals("ThinkPad T14 Gen 5", Known(said).look.besides("lenovo at work"))
        assertEquals("", Known(said).look.besides("Lenovo ThinkPad T14 Gen 5"))
        assertEquals("Steam Deck", Known(Said("Steam", "Steam Deck")).look.besides("The small one"))
        assertEquals("", Known().look.besides("Studio PC"))
    }

    @Test
    fun `an answer from another version is read as far as it goes`() {
        val newer = saidIn(Json.parseToJsonElement("""{"maker":"Valve","model":"Steam Deck","form":"handheld","system":"SteamOS","distribution":"steamos","wheels":4}"""))
        assertEquals(Said("Valve", "Steam Deck", Form.DESKTOP, "SteamOS", "steamos"), newer)
        assertEquals(Said(), saidIn(Json.parseToJsonElement("{}")))
        assertNull(runCatching { saidIn(Json.parseToJsonElement("[]")) }.getOrNull())
    }

    @Test
    fun `it reads what the computer writes`() {
        val written = """{"maker":"HP","model":"Pavilion All-in-One 27","form":"all-in-one","system":"Windows 11","distribution":"windows"}"""
        assertEquals(Said("HP", "Pavilion All-in-One 27", Form.ALL_IN_ONE, "Windows 11", "windows"), saidIn(Json.parseToJsonElement(written)))
    }
}
