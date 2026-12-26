package dev.orither.feature.access

import android.content.SharedPreferences
import java.lang.reflect.Proxy
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.serialization.json.Json

class SwitchesTest {
    /** The app's private file, as far as [Switches] uses it: it outlives the object, as over an update or a restart. */
    private val file = HashMap<String, Set<String>>()

    @Suppress("UNCHECKED_CAST")
    private fun memory(): SharedPreferences {
        val loader = javaClass.classLoader
        lateinit var editor: Any
        editor = Proxy.newProxyInstance(loader, arrayOf(SharedPreferences.Editor::class.java)) { _, method, arguments ->
            if (method.name == "putStringSet") file[arguments[0] as String] = arguments[1] as Set<String>
            if (method.returnType == Void.TYPE) null else editor
        }
        return Proxy.newProxyInstance(loader, arrayOf(SharedPreferences::class.java)) { _, method, arguments ->
            if (method.name == "getStringSet") file[arguments[0]] ?: arguments[1] else editor
        } as SharedPreferences
    }

    private fun json(text: String) = Json.parseToJsonElement(text)

    private fun start(vararg options: String) = json("""{"options": [${options.joinToString { "\"$it\"" }}], "channels": 2}""")

    /** One request of a computer for each thing it can use that way. */
    private val requests = mapOf(
        What.NOTIFICATIONS to Triple("notifications", "list", "{}"),
        What.MESSAGES to Triple("sms", "threads", "{}"),
        What.CALLS to Triple("calls", "answer", """{"id": "1"}"""),
        What.CONTACTS to Triple("calls", "contacts", "{}"),
        What.WHATSAPP to Triple("whatsapp", "chats", "{}"),
        What.APPS to Triple("apps", "open", """{"package": "a"}"""),
        What.APP_WINDOWS to Triple("screen", "start", start("audio=false", "new_display=800x600/200").toString()),
        What.SCREEN to Triple("screen", "start", start("video_codec=h264", "audio=false").toString()),
        What.CLIPBOARD to Triple("clipboard", "follow", """{"on": true}"""),
        What.MICROPHONE to Triple("screen", "start", start("video=false", "audio=true", "audio_source=mic").toString()),
        What.SPEAKER to Triple("speaker", "play", "{}"),
        What.CAMERA to Triple("screen", "start", start("video=true", "audio=false", "video_source=camera").toString()),
        What.PHOTOS to Triple("gallery", "items", "{}"),
        What.FILES to Triple("files", "list", "{}"),
        What.HANDOFF to Triple("screen", "foreground", "null"),
    )

    @Test
    fun everythingTurnedOffIsRefusedAndNothingElse() {
        // Touches and typing go on inside a capture, and the last two are the phone's own doing.
        val elsewhere = setOf(What.TOUCH, What.TYPING, What.BACKGROUND, What.RESTARTS)
        assertEquals(What.entries.toSet() - elsewhere, requests.keys)
        for (off in requests.keys) {
            val switches = Switches(memory())
            What.entries.forEach { switches.set(it, it != off) }
            for ((what, request) in requests) {
                val (feature, method, body) = request
                assertEquals(what != off, switches.allows(HOME, feature, method, json(body)), "$feature/$method with $off off")
            }
        }
    }

    @Test
    fun aCaptureIsOfOneThing() {
        assertEquals(What.SCREEN, captured(start("video_codec=h264")))
        assertEquals(What.SCREEN, captured(start("audio_source=playback")))
        assertEquals(What.MICROPHONE, captured(start("video=false", "audio_source=voice-call")))
        val several = listOf(
            start("video_source=camera", "audio_source=mic"),
            start("audio_source=mic"),
            start("video_source=camera", "audio=false", "audio=true"),
            start("video=false", "video=true", "audio_source=mic-unprocessed"),
            start("new_display", "new_display=800x600/200", "audio_source=mic"),
            start("video=false", "audio=false"),
        )
        for (options in several) assertFailsWith<IllegalStateException>(options.toString()) { captured(options) }
    }

    @Test
    fun aRefusalSaysWhoTurnedItOff() {
        val switches = Switches(memory())
        switches.set(What.FILES, false)
        assertEquals("Turned off on the phone", assertFailsWith<TurnedOff> { switches.check(HOME, "files", "read", json("{}")) }.message)
        switches.check(HOME, "system", "battery", json("{}"))
        switches.check(HOME, "access", "ask", json("""{"id": "files"}"""))
        // Asking changed nothing.
        assertEquals(setOf(What.FILES), switches.off.value)
    }

    @Test
    fun aListServesWhateverStillNeedsIt() {
        val switches = Switches(memory())
        switches.set(What.APPS, false)
        assertTrue(switches.allows(HOME, "apps", "list", json("{}")))
        switches.set(What.APP_WINDOWS, false)
        assertFalse(switches.allows(HOME, "apps", "list", json("{}")))
        assertTrue(switches.allows(HOME, "apps", "icon", json("{}")))
    }

    @Test
    fun theSwitchOutlivesTheApp() {
        Switches(memory()).set(What.SCREEN, false)
        assertEquals(setOf(What.SCREEN), Switches(memory()).off.value)
        Switches(memory()).set(What.SCREEN, true)
        assertEquals(emptySet(), Switches(memory()).off.value)
    }

    @Test
    fun turningAThingOffEndsWhatRuns() {
        val closed = mutableListOf<String>()
        val streams = Streams<String>(isOpen = { it !in closed }, close = closed::add)
        streams.add("photo", HOME, setOf(What.PHOTOS))
        streams.add("icon", HOME, setOf(What.APPS, What.NOTIFICATIONS))
        streams.add("adb", HOME, emptySet())
        streams.end { setOf(What.PHOTOS, What.APPS) }
        assertEquals(listOf("photo"), closed)
        streams.end { setOf(What.PHOTOS, What.APPS, What.NOTIFICATIONS) }
        assertEquals(listOf("photo", "icon"), closed)
    }

    @Test
    fun theClipboardIsKeptFromOneComputerAlone() {
        val switches = Switches(memory())
        switches.shareClipboard(WORK, false)
        for ((what, request) in requests) {
            val (feature, method, body) = request
            assertTrue(switches.allows(HOME, feature, method, json(body)), "$feature/$method at home")
            assertEquals(what != What.CLIPBOARD, switches.allows(WORK, feature, method, json(body)), "$feature/$method at work")
        }
        // No tap, no setup and no other computer changed what counts for all.
        assertEquals(emptySet(), switches.off.value)
        assertEquals(setOf(What.CLIPBOARD), Switches(memory()).offFor(WORK), "after a restart")
        switches.shareClipboard(WORK, true)
        assertEquals(emptySet(), Switches(memory()).offFor(WORK))
    }

    @Test
    fun keepingTheClipboardFromOneComputerEndsOnlyItsStreams() {
        val closed = mutableListOf<String>()
        val streams = Streams<String>(isOpen = { it !in closed }, close = closed::add)
        val switches = Switches(memory())
        streams.add("at home", HOME, setOf(What.CLIPBOARD))
        streams.add("at work", WORK, setOf(What.CLIPBOARD))
        streams.add("a photo at work", WORK, setOf(What.PHOTOS))
        switches.shareClipboard(WORK, false)
        streams.end(switches::offFor)
        assertEquals(listOf("at work"), closed)
    }

    private companion object {
        const val HOME = "home"
        const val WORK = "work"
    }
}
