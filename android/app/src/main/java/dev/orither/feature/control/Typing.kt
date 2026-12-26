package dev.orither.feature.control

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.InputMethod
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import androidx.annotation.RequiresApi
import dev.orither.feature.capture.Message

/** Puts what is typed at the computer into the field that has the cursor on the phone. Both answer false when none has. */
internal interface Typing {
    fun text(typed: String): Boolean
    fun key(key: Message.Key): Boolean
}

/**
 * From Android 13 on: an accessibility service has an input method of its own beside the
 * keyboard, which gives it no more than a keyboard gets and reads nothing.
 */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal class MethodTyping(private val method: () -> InputMethod?) : Typing {
    private val field: InputMethod.AccessibilityInputConnection?
        get() = method()?.takeIf { it.currentInputStarted }?.currentInputConnection

    /** Whether the last thing sent was a key, which reaches the field later than text sent after it would. */
    private var keyed = false

    override fun text(typed: String): Boolean {
        val field = field ?: return false
        // Asks for nothing: the answer comes once the app has taken the keys before it.
        if (keyed) field.getCursorCapsMode(0)
        keyed = false
        field.commitText(typed, 1, null)
        return true
    }

    override fun key(key: Message.Key): Boolean {
        val field = field ?: return false
        keyed = true
        val now = SystemClock.uptimeMillis()
        val event = KeyEvent(
            now, now, key.action, key.code, key.repeat, key.meta,
            KeyCharacterMap.VIRTUAL_KEYBOARD, 0,
            KeyEvent.FLAG_SOFT_KEYBOARD or KeyEvent.FLAG_KEEP_TOUCH_MODE,
            InputDevice.SOURCE_KEYBOARD,
        )
        field.sendKeyEvent(event)
        return true
    }
}

/**
 * Android 10 to 12: the service finds the focused field, reads what is in it, and replaces it with
 * the text as it would be after the key. Nothing else on the screen is read, and nothing before
 * somebody types at the computer.
 */
internal class FieldTyping(private val service: AccessibilityService) : Typing {
    /** A password as typed so far: Android gives only dots for it, which must not be written back. */
    private var secret: Pair<AccessibilityNodeInfo, String>? = null

    private fun field(): AccessibilityNodeInfo? =
        service.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable }

    override fun text(typed: String): Boolean {
        val field = field() ?: return false
        change(field) { it.type(typed) }
        return true
    }

    override fun key(key: Message.Key): Boolean {
        val field = field() ?: return false
        if (key.action != KeyEvent.ACTION_DOWN) return true
        val control = key.meta and KeyEvent.META_CTRL_ON != 0
        val shift = key.meta and KeyEvent.META_SHIFT_ON != 0
        when (key.code) {
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> enter(field)
            KeyEvent.KEYCODE_DEL -> change(field) { it.delete(Edit.Key.BACKSPACE, control) }
            KeyEvent.KEYCODE_FORWARD_DEL -> change(field) { it.delete(Edit.Key.DELETE, control) }
            KeyEvent.KEYCODE_DPAD_LEFT -> change(field) { it.move(Edit.Key.LEFT, shift, control) }
            KeyEvent.KEYCODE_DPAD_RIGHT -> change(field) { it.move(Edit.Key.RIGHT, shift, control) }
            KeyEvent.KEYCODE_MOVE_HOME -> change(field) { it.move(Edit.Key.HOME, shift, control) }
            KeyEvent.KEYCODE_MOVE_END -> change(field) { it.move(Edit.Key.END, shift, control) }
            KeyEvent.KEYCODE_A -> if (control) change(field) { it.selectAll() }
            KeyEvent.KEYCODE_C -> if (control) field.performAction(AccessibilityNodeInfo.ACTION_COPY)
            KeyEvent.KEYCODE_X -> if (control) field.performAction(AccessibilityNodeInfo.ACTION_CUT)
            KeyEvent.KEYCODE_V -> if (control) field.performAction(AccessibilityNodeInfo.ACTION_PASTE)
            else -> return false
        }
        return true
    }

    private fun enter(field: AccessibilityNodeInfo) {
        if (field.isMultiLine) {
            change(field) { it.type("\n") }
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            field.performAction(AccessibilityAction.ACTION_IME_ENTER.id)
        }
    }

    private fun change(field: AccessibilityNodeInfo, edit: (Edit) -> Edit) {
        val before = read(field)
        val after = edit(before)
        if (after.text != before.text) {
            val text = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, after.text) }
            field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, text)
        }
        secret = if (field.isPassword) field to after.text else null
        val selection = Bundle().apply {
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, after.start)
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, after.end)
        }
        field.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selection)
    }

    private fun read(field: AccessibilityNodeInfo): Edit {
        // An empty field gives its hint for its text.
        val shown = if (field.isShowingHintText) "" else field.text?.toString().orEmpty()
        val text = if (field.isPassword) {
            secret?.takeIf { (typed, text) -> typed == field && text.length == shown.length }?.second.orEmpty()
        } else {
            shown
        }
        val end = field.textSelectionEnd.takeIf { it in 0..text.length } ?: text.length
        val start = field.textSelectionStart.takeIf { it in 0..text.length } ?: end
        return Edit(text, start, end)
    }
}
