package dev.orither.feature.input

import android.view.KeyEvent
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class AccelerationTest {
    @Test
    fun slowMotionStaysPreciseAndFastMotionGoesFar() {
        assertEquals(1.2f, Acceleration.gain(0f), 0.0001f)
        assertEquals(5f, Acceleration.gain(10f), 0.0001f)
        val speeds = (0..40).map { it * 0.05f }
        speeds.zipWithNext().forEach { (slower, faster) -> assertTrue(Acceleration.gain(slower) <= Acceleration.gain(faster)) }
    }

    @Test
    fun keepsTheDirection() {
        val (dx, dy) = Acceleration().apply(3f, -4f, 8)
        assertEquals(-4f / 3f, dy / dx, 0.0001f)
    }

    @Test
    fun theGainGrowsGraduallyWithinAFlick() {
        val acceleration = Acceleration()
        val first = acceleration.apply(1f, 0f, 16).first
        val gains = (1..6).map { acceleration.apply(20f, 0f, 8).first / 20f }
        assertTrue(first < 2f)
        gains.zipWithNext().forEach { (before, after) -> assertTrue(after >= before) }
        assertTrue(gains.first() < gains.last())
    }
}

class CoalescedTest {
    @Test
    fun slowMotionAddsUpInsteadOfGettingLost() {
        val coalesced = Coalesced()
        coalesced.add(0.04f, 0f)
        assertNull(coalesced.take())
        coalesced.add(0.04f, 0f)
        assertEquals(0.1f to 0f, coalesced.take())
        repeat(25) { coalesced.add(0.04f, -0.02f) }
        val (dx, dy) = coalesced.take()!!
        assertEquals(1f, dx, 0.11f)
        assertEquals(-0.5f, dy, 0.11f)
    }
}

private class Recorded : TrackpadOutput {
    val events = mutableListOf<String>()
    var moved = 0f to 0f
    var scrolled = 0f to 0f

    override fun move(dx: Float, dy: Float) {
        moved = moved.first + dx to moved.second + dy
    }

    override fun scroll(dx: Float, dy: Float) {
        scrolled = scrolled.first + dx to scrolled.second + dy
    }

    override fun scrollEnded() {
        events += "scrolled"
    }

    override fun click(button: String) {
        events += "click $button"
    }

    override fun button(button: String, down: Boolean) {
        events += "$button ${if (down) "down" else "up"}"
    }

    override fun zoom(steps: Int) {
        events += "zoom $steps"
    }
}

class TrackpadTest {
    private val out = Recorded()
    private val trackpad = Trackpad(out)

    @Test
    fun aTapClicksOnceNoDragCanFollow() {
        trackpad.down(1, 10f, 10f, 0)
        trackpad.up(1, 80)
        trackpad.expire(150)
        assertEquals(emptyList(), out.events)
        trackpad.expire(80 + Trackpad.DRAG_WINDOW_MS)
        assertEquals(listOf("click left"), out.events)
    }

    @Test
    fun twoFingersRightClickAndThreeMiddleClick() {
        trackpad.down(1, 10f, 10f, 0)
        trackpad.down(2, 40f, 10f, 20)
        trackpad.up(1, 100)
        trackpad.up(2, 110)
        trackpad.down(1, 10f, 10f, 1000)
        trackpad.down(2, 40f, 10f, 1010)
        trackpad.down(3, 70f, 10f, 1020)
        trackpad.up(3, 1100)
        trackpad.up(2, 1100)
        trackpad.up(1, 1110)
        assertEquals(listOf("click right", "click middle"), out.events)
    }

    @Test
    fun oneFingerMovesThePointerAndDoesNotClick() {
        trackpad.down(1, 0f, 0f, 0)
        (1..10).forEach { trackpad.move(1, it * 5f, 0f, it * 8L) }
        trackpad.up(1, 90)
        trackpad.expire(1000)
        assertTrue(out.moved.first > 50f)
        assertEquals(0f, out.moved.second)
        assertEquals(emptyList(), out.events)
    }

    @Test
    fun twoFingersScrollTheWayTheyMoveTheContent() {
        trackpad.down(1, 0f, 100f, 0)
        trackpad.down(2, 40f, 100f, 5)
        (1..10).forEach {
            trackpad.move(1, 0f, 100f - it * 5f, it * 8L)
            trackpad.move(2, 40f, 100f - it * 5f, it * 8L)
        }
        trackpad.up(1, 120)
        trackpad.up(2, 125)
        // The fingers went up 50 dp, so the view scrolls down, as the content follows them.
        assertEquals(0f, out.moved.first)
        assertTrue(out.scrolled.second > 0f)
        assertEquals(listOf("scrolled"), out.events)
    }

    @Test
    fun aTapAndATouchDragWithTheButtonHeld() {
        trackpad.down(1, 0f, 0f, 0)
        trackpad.up(1, 60)
        trackpad.down(1, 0f, 0f, 160)
        (1..10).forEach { trackpad.move(1, it * 4f, 0f, 160 + it * 8L) }
        trackpad.up(1, 600)
        trackpad.expire(2000)
        assertEquals(listOf("left down", "left up"), out.events)
        assertTrue(out.moved.first > 0f)
    }

    @Test
    fun twoQuickTapsAreADoubleClick() {
        trackpad.down(1, 0f, 0f, 0)
        trackpad.up(1, 60)
        trackpad.down(1, 0f, 0f, 160)
        trackpad.up(1, 220)
        trackpad.expire(2000)
        assertEquals(listOf("left down", "left up", "click left"), out.events)
    }

    @Test
    fun aTapThenATwoFingerTapIsAClickAndARightClick() {
        trackpad.down(1, 0f, 0f, 0)
        trackpad.up(1, 60)
        trackpad.down(1, 0f, 0f, 160)
        trackpad.down(2, 30f, 0f, 170)
        trackpad.up(1, 240)
        trackpad.up(2, 250)
        assertEquals(listOf("left down", "left up", "click right"), out.events)
    }

    @Test
    fun aLongPressIsNotATap() {
        trackpad.down(1, 0f, 0f, 0)
        trackpad.up(1, 800)
        trackpad.expire(5000)
        assertEquals(emptyList(), out.events)
    }

    @Test
    fun aPinchZoomsWhenZoomingIsOn() {
        trackpad.zooming = true
        trackpad.down(1, 100f, 100f, 0)
        trackpad.down(2, 140f, 100f, 5)
        // The gap doubles, from 40 to 80 dp: the screen should zoom about four times, which is
        // seven of KWin's steps of 1.2 (3.6 times), not yet eight.
        (1..10).forEach { trackpad.move(2, 140f + it * 4f, 100f, 5 + it * 8L) }
        val zoomedIn = zooms().sum()
        assertEquals(7, zoomedIn)
        // And back to under 40: at least as many steps out.
        (1..11).forEach { trackpad.move(2, 180f - it * 4f, 100f, 100 + it * 8L) }
        trackpad.up(1, 300)
        trackpad.up(2, 305)
        assertTrue(zooms().filter { it < 0 }.sum() <= -zoomedIn)
        assertEquals(0f to 0f, out.scrolled)
        // No right click either: the fingers travelled.
        assertEquals(zooms().size, out.events.size)
    }

    @Test
    fun aPinchFitsTheComputersStep() {
        // Windows' Magnifier doubles at its first step: the same pinch takes far fewer.
        val windows = object : TrackpadOutput by out {
            override val zoomStep = 2f
        }
        val pad = Trackpad(windows)
        pad.zooming = true
        pad.down(1, 100f, 100f, 0)
        pad.down(2, 140f, 100f, 5)
        (1..10).forEach { pad.move(2, 140f + it * 4f, 100f, 5 + it * 8L) }
        assertEquals(2, zooms().sum())
    }

    @Test
    fun aComputerThatZoomsSmoothlyGetsThePinchAsItGoes() {
        val smooth = object : TrackpadOutput by out {
            override val zoomsSmoothly = true
            override fun pinch(ratio: Float) {
                out.events += "pinch %.2f".format(ratio)
            }
            override fun pinchEnded(done: Boolean) {
                out.events += if (done) "zoomed" else "pinch ended"
            }
            override fun pinchReady() {
                out.events += "ready"
            }
        }
        val pad = Trackpad(smooth)
        pad.zooming = true
        // The computer makes its touchpad as zooming starts, before the first pinch.
        assertEquals(listOf("ready"), out.events)
        out.events.clear()
        pad.down(1, 100f, 100f, 0)
        pad.down(2, 140f, 100f, 5)
        (1..4).forEach { pad.move(2, 140f + it * 10f, 100f, 5 + it * 8L) }
        pad.up(2, 100)
        pad.up(1, 105)
        assertEquals(listOf("pinch 1.25", "pinch 1.50", "pinch 1.75", "pinch 2.00", "pinch ended"), out.events)
        // No steps, and no right click.
        assertTrue(zooms().isEmpty())
        pad.zooming = false
        assertEquals("zoomed", out.events.last())
    }

    private fun zooms() = out.events.filter { it.startsWith("zoom") }.map { it.removePrefix("zoom ").toInt() }

    @Test
    fun twoFingersStillScrollWhenZoomingIsOff() {
        trackpad.down(1, 100f, 100f, 0)
        trackpad.down(2, 140f, 100f, 5)
        (1..10).forEach { trackpad.move(2, 140f + it * 4f, 100f, 5 + it * 8L) }
        assertTrue(out.events.none { it.startsWith("zoom") })
    }

    @Test
    fun cancellingLetsGoOfADrag() {
        trackpad.down(1, 0f, 0f, 0)
        trackpad.up(1, 60)
        trackpad.down(1, 0f, 0f, 160)
        trackpad.cancel()
        assertEquals(listOf("left down", "left up"), out.events)
    }
}

class EditTest {
    @Test
    fun aRewrittenWordSendsOnlyWhatChanged() {
        assertEquals(Edit(0, "h"), edit("", "h"))
        assertEquals(Edit(0, "el"), edit("h", "hel"))
        assertEquals(Edit(2, "y"), edit("hel", "hy"))
        assertEquals(Edit(1, "ey "), edit("hy", "hey "))
        // A suggestion picked for the word before: back to where they part, then the rest.
        assertEquals(Edit(3, "he "), edit("teh ", "the "))
    }

    @Test
    fun anEmojiTakesOneBackspace() {
        assertEquals(Edit(1, "!"), edit("hi😀", "hi!"))
        assertEquals(Edit(3, ""), edit("abc", ""))
    }
}

class KeyNameTest {
    @Test
    fun namesTheKeysKeyboardsSendAsEvents() {
        assertEquals("Backspace", keyName(KeyEvent.KEYCODE_DEL))
        assertEquals("Enter", keyName(KeyEvent.KEYCODE_ENTER))
        assertEquals("ArrowLeft", keyName(KeyEvent.KEYCODE_DPAD_LEFT))
        assertEquals("F1", keyName(KeyEvent.KEYCODE_F1))
        assertEquals("F12", keyName(KeyEvent.KEYCODE_F12))
        assertNull(keyName(KeyEvent.KEYCODE_BACK))
        assertNull(keyName(KeyEvent.KEYCODE_A))
    }
}

class HeldTest {
    private val sent = mutableListOf<String>()
    private val tapped = mutableListOf<String>()
    private val held = Held({ name, down -> sent += "$name ${if (down) "down" else "up"}" }) { tapped += it }

    @Test
    fun aTapOfSuperIsAPressAndARelease() {
        held.press(RemoteInput.META, 0)
        assertEquals(listOf("Meta down"), sent)
        held.release(RemoteInput.META, 80)
        assertEquals(listOf("Meta down", "Meta up"), sent)
        assertEquals(emptyList(), tapped)
    }

    @Test
    fun aTapOfControlArmsItAndSendsNothing() {
        held.press(RemoteInput.CONTROL, 0)
        held.release(RemoteInput.CONTROL, 120)
        assertEquals(emptyList(), sent)
        assertEquals(listOf(RemoteInput.CONTROL), tapped)
    }

    @Test
    fun controlGoesDownWithTheFirstThingThatGoesOutAndUpWhenLetGo() {
        held.press(RemoteInput.CONTROL, 0)
        held.press(RemoteInput.ALT, 10)
        held.flush()
        held.flush()
        held.release(RemoteInput.ALT, 50)
        held.release(RemoteInput.CONTROL, 60)
        assertEquals(listOf("Control down", "Alt down", "Alt up", "Control up"), sent)
        assertEquals(emptyList(), tapped)
    }

    @Test
    fun holdingAltAloneIsAPressWhenLetGo() {
        held.press(RemoteInput.ALT, 0)
        held.release(RemoteInput.ALT, Held.TAP_MS + 200)
        assertEquals(listOf("Alt down", "Alt up"), sent)
        assertEquals(emptyList(), tapped)
    }

    @Test
    fun nothingStaysDownWhenTheKeysGoAway() {
        held.press(RemoteInput.META, 0)
        held.press(RemoteInput.CONTROL, 5)
        held.flush()
        held.releaseAll()
        assertEquals(setOf("Meta up", "Control up"), sent.drop(2).toSet())
        assertEquals(emptySet(), held.keys)
        held.release(RemoteInput.META, 100)
        assertEquals(4, sent.size)
    }
}
