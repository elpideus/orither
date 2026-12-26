package dev.orither.feature.control

import android.accessibilityservice.AccessibilityService
import android.content.Context
import android.media.AudioManager
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.view.KeyEvent
import dev.orither.feature.access.Switches
import dev.orither.feature.access.What
import dev.orither.feature.capture.Message
import dev.orither.feature.capture.Spot
import java.util.concurrent.Executors

/** What a message from a computer's window uses, or null for one that concerns the picture alone. */
internal fun uses(message: Message): What? = when (message) {
    is Message.Touch, is Message.Scroll, is Message.Back, is Message.Power -> What.TOUCH
    is Message.Key -> if (message.code in BUTTONS) What.TOUCH else What.TYPING
    is Message.Text -> What.TYPING
    is Message.StartApp, is Message.Resize, is Message.BitRate, Message.ResetVideo -> null
}

/** Whether it only lets go of what was pressed. That always passes, or a finger would stay down for ever. */
internal fun letsGo(message: Message): Boolean = when (message) {
    is Message.Touch -> message.action == KeyEvent.ACTION_UP
    is Message.Key -> message.action == KeyEvent.ACTION_UP
    is Message.Back -> message.action == KeyEvent.ACTION_UP
    is Message.Power -> message.on
    else -> false
}

/** Whether the person lets a computer do this. */
internal fun Switches.passes(message: Message): Boolean = letsGo(message) || uses(message) !in off.value

/** The keys that are buttons of the phone rather than typing. */
private val BUTTONS = setOf(
    KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_APP_SWITCH, KeyEvent.KEYCODE_NOTIFICATION,
    KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_SLEEP, KeyEvent.KEYCODE_WAKEUP, KeyEvent.KEYCODE_SYSRQ,
    KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_MUTE,
    KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_MEDIA_PLAY, KeyEvent.KEYCODE_MEDIA_PAUSE,
    KeyEvent.KEYCODE_MEDIA_NEXT, KeyEvent.KEYCODE_MEDIA_PREVIOUS, KeyEvent.KEYCODE_MEDIA_STOP,
)

/**
 * Does on the phone what a computer's window asks, through [ControlService]: what the engine's
 * scrcpy server does with the same messages. Without the service it does nothing, and the computer
 * hears from `screen/touch` that its clicks go nowhere.
 */
internal class Steering(
    private val context: Context,
    /** Where on the screen a place in the picture is, or null if that picture is gone. */
    private val place: (Spot) -> Place?,
    screen: () -> Place,
) {
    private val service get() = ControlService.running.value
    private val touches = Touches({ service }, screen)

    /** Typing waits for the app that has the field, which must not hold up a finger. */
    private val typing = Executors.newSingleThreadExecutor()

    fun take(message: Message) {
        when (message) {
            is Message.Touch -> place(message.at)?.let {
                if (message.action == KeyEvent.ACTION_DOWN) wake()
                touches.touch(message.action, message.pointer, it)
            }
            is Message.Scroll -> place(message.at)?.let { touches.scroll(it, message.horizontal, message.vertical) }
            // As scrcpy does it: a screen that is off comes on instead.
            is Message.Back -> if (message.action == KeyEvent.ACTION_DOWN && !wake()) global(AccessibilityService.GLOBAL_ACTION_BACK)
            is Message.Key -> if (message.code in BUTTONS) button(message) else typing.execute { key(message) }
            is Message.Text -> typing.execute { service?.typing?.text(message.text) }
            is Message.Power -> service?.dim(!message.on)
            is Message.StartApp, is Message.Resize, is Message.BitRate, Message.ResetVideo -> Unit
        }
    }

    fun close() {
        touches.close()
        typing.shutdown()
        service?.dim(false)
    }

    private fun button(key: Message.Key) {
        if (key.code in VOLUME || key.code in MEDIA) return sound(key)
        if (key.action != KeyEvent.ACTION_DOWN || key.repeat > 0) return
        when (key.code) {
            KeyEvent.KEYCODE_HOME -> if (!wake()) global(AccessibilityService.GLOBAL_ACTION_HOME)
            KeyEvent.KEYCODE_BACK -> if (!wake()) global(AccessibilityService.GLOBAL_ACTION_BACK)
            KeyEvent.KEYCODE_APP_SWITCH -> global(AccessibilityService.GLOBAL_ACTION_RECENTS)
            KeyEvent.KEYCODE_NOTIFICATION -> global(AccessibilityService.GLOBAL_ACTION_NOTIFICATIONS)
            KeyEvent.KEYCODE_SYSRQ -> global(AccessibilityService.GLOBAL_ACTION_TAKE_SCREENSHOT)
            KeyEvent.KEYCODE_WAKEUP -> wake()
            KeyEvent.KEYCODE_SLEEP -> global(AccessibilityService.GLOBAL_ACTION_LOCK_SCREEN)
            KeyEvent.KEYCODE_POWER -> if (!wake()) global(AccessibilityService.GLOBAL_ACTION_LOCK_SCREEN)
        }
    }

    private fun sound(key: Message.Key) {
        val audio = context.getSystemService(AudioManager::class.java)
        if (key.code in MEDIA) {
            val now = SystemClock.uptimeMillis()
            audio.dispatchMediaKeyEvent(KeyEvent(now, now, key.action, key.code, key.repeat))
        } else if (key.action == KeyEvent.ACTION_DOWN) {
            audio.adjustSuggestedStreamVolume(VOLUME.getValue(key.code), AudioManager.USE_DEFAULT_STREAM_TYPE, AudioManager.FLAG_SHOW_UI)
        }
    }

    /** A key that is no button: for the field with the cursor, or, with none, for whatever has the focus. */
    private fun key(key: Message.Key) {
        val service = service ?: return
        if (service.typing.key(key) || key.action != KeyEvent.ACTION_DOWN) return
        val action = if (key.code == KeyEvent.KEYCODE_ESCAPE) {
            AccessibilityService.GLOBAL_ACTION_BACK
        } else {
            DIRECTIONS[key.code]?.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU }
        }
        action?.let(service::performGlobalAction)
    }

    private fun global(action: Int) {
        service?.performGlobalAction(action)
    }

    /** Turns the screen on if it is off, and says whether it was. */
    fun wake(): Boolean {
        if (context.getSystemService(PowerManager::class.java).isInteractive) return false
        WakeActivity.start(context)
        return true
    }

    private companion object {
        val VOLUME = mapOf(
            KeyEvent.KEYCODE_VOLUME_UP to AudioManager.ADJUST_RAISE,
            KeyEvent.KEYCODE_VOLUME_DOWN to AudioManager.ADJUST_LOWER,
            KeyEvent.KEYCODE_VOLUME_MUTE to AudioManager.ADJUST_TOGGLE_MUTE,
        )
        val MEDIA = setOf(
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_MEDIA_PLAY, KeyEvent.KEYCODE_MEDIA_PAUSE,
            KeyEvent.KEYCODE_MEDIA_NEXT, KeyEvent.KEYCODE_MEDIA_PREVIOUS, KeyEvent.KEYCODE_MEDIA_STOP,
        )

        /** Android 13 lets the service move the focus as a remote control does. */
        val DIRECTIONS = mapOf(
            KeyEvent.KEYCODE_DPAD_UP to AccessibilityService.GLOBAL_ACTION_DPAD_UP,
            KeyEvent.KEYCODE_DPAD_DOWN to AccessibilityService.GLOBAL_ACTION_DPAD_DOWN,
            KeyEvent.KEYCODE_DPAD_LEFT to AccessibilityService.GLOBAL_ACTION_DPAD_LEFT,
            KeyEvent.KEYCODE_DPAD_RIGHT to AccessibilityService.GLOBAL_ACTION_DPAD_RIGHT,
            KeyEvent.KEYCODE_ENTER to AccessibilityService.GLOBAL_ACTION_DPAD_CENTER,
        )
    }
}
