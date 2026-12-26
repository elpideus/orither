package dev.orither.feature.input

import android.annotation.SuppressLint
import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/** Where typing goes. Key names are those of the `input` feature's `key` notice. */
interface Typist {
    fun type(text: String)

    fun press(key: String)

    /** Takes back characters the keyboard has since rewritten. */
    fun erase(count: Int)
}

/**
 * An invisible view that holds the soft keyboard and hands what it types to [typist].
 *
 * It describes itself as an ordinary text field, so the keyboard suggests words and corrects
 * them as it would anywhere, but learns nothing from it: what goes to a computer may be a
 * password. It capitalizes nothing by itself, since it cannot know where a sentence starts on
 * the computer, and a command in a terminal starts with a small letter. The field holds what was typed since the computer's text
 * cursor last went somewhere this cannot know ([forget]), and every change the keyboard makes
 * to it reaches the computer as Backspaces and text ([Connection]).
 */
@SuppressLint("ViewConstructor")
class KeyCatcher(context: Context, private val typist: Typist) : View(context) {
    private val keyboard = context.getSystemService(InputMethodManager::class.java)

    /** Whether the keyboard should come back when the window does. */
    private var wanted = true

    private var connection: Connection? = null

    init {
        isFocusable = true
        isFocusableInTouchMode = true
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(attributes: EditorInfo): InputConnection {
        attributes.inputType = InputType.TYPE_CLASS_TEXT
        attributes.imeOptions = EditorInfo.IME_ACTION_NONE or
            EditorInfo.IME_FLAG_NO_ENTER_ACTION or
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        attributes.initialSelStart = 0
        attributes.initialSelEnd = 0
        return Connection(this, typist, keyboard).also { connection = it }
    }

    /** Brings the keyboard up, unless it is up already. */
    fun summon() {
        wanted = true
        if (!hasFocus()) requestFocus()
        val shown = ViewCompat.getRootWindowInsets(this)?.isVisible(WindowInsetsCompat.Type.ime()) == true
        if (!shown) keyboard.showSoftInput(this, 0)
    }

    fun dismiss() {
        wanted = false
        keyboard.hideSoftInputFromWindow(windowToken, 0)
    }

    /** Whether the keyboard is meant to be up, as [summon] and [dismiss] left it. */
    val summoned: Boolean get() = wanted

    /**
     * The computer's text cursor moved somewhere else, or a shortcut went out: the word being
     * typed and the text before it are no longer what the computer has there.
     */
    fun forget() {
        val connection = connection ?: return
        if (!connection.forget()) return
        // Not from inside the keyboard's own call, which may still be running.
        post { keyboard.restartInput(this) }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        // The keyboard only comes for a view that is in a window and focused.
        post { if (wanted) summon() }
    }

    override fun onDetachedFromWindow() {
        // The last moment to send the keyboard away: without its window this cannot.
        keyboard.hideSoftInputFromWindow(windowToken, 0)
        super.onDetachedFromWindow()
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (hasWindowFocus && wanted) post { summon() }
    }

    /** A hardware keyboard's keys. Back and anything without a name stay the system's. */
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (!handled(event, typist)) return super.onKeyDown(keyCode, event)
        // Typed past the field, which no longer matches the computer.
        forget()
        return true
    }
}

/** Keys that keyboards send as events rather than text, by the names the computer knows. */
internal fun keyName(keyCode: Int): String? = when (keyCode) {
    KeyEvent.KEYCODE_DEL -> "Backspace"
    KeyEvent.KEYCODE_FORWARD_DEL -> "Delete"
    KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> "Enter"
    KeyEvent.KEYCODE_TAB -> "Tab"
    KeyEvent.KEYCODE_ESCAPE -> "Escape"
    KeyEvent.KEYCODE_SPACE -> "Space"
    KeyEvent.KEYCODE_DPAD_LEFT -> "ArrowLeft"
    KeyEvent.KEYCODE_DPAD_RIGHT -> "ArrowRight"
    KeyEvent.KEYCODE_DPAD_UP -> "ArrowUp"
    KeyEvent.KEYCODE_DPAD_DOWN -> "ArrowDown"
    KeyEvent.KEYCODE_MOVE_HOME -> "Home"
    KeyEvent.KEYCODE_MOVE_END -> "End"
    KeyEvent.KEYCODE_PAGE_UP -> "PageUp"
    KeyEvent.KEYCODE_PAGE_DOWN -> "PageDown"
    in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> "F${keyCode - KeyEvent.KEYCODE_F1 + 1}"
    else -> null
}

/** Passes a key press on, by name or by the character it types. Returns whether it was one. */
private fun handled(event: KeyEvent, typist: Typist): Boolean {
    if (event.action != KeyEvent.ACTION_DOWN) return keyName(event.keyCode) != null
    keyName(event.keyCode)?.let {
        typist.press(it)
        return true
    }
    val character = event.getUnicodeChar(event.metaState)
    if (character <= 0) return false
    typist.type(String(Character.toChars(character)))
    return true
}

/** How to turn the text the computer was sent into the text the keyboard now has. */
data class Edit(val erase: Int, val type: String)

/** The Backspaces and characters that turn [from] into [to], keeping what they start with. */
internal fun edit(from: String, to: String): Edit {
    // By code points, since the computer erases an emoji with one Backspace, not two.
    val before = from.codePoints().toArray()
    val after = to.codePoints().toArray()
    var same = 0
    while (same < before.size && same < after.size && before[same] == after[same]) same++
    return Edit(before.size - same, String(after, same, after.size - same))
}

/**
 * Takes the keyboard's edits on a field of its own, the way a text editor would, and after
 * each one (or each batch of them) sends the computer what turns the text it has into the
 * field's: Backspaces back to where the two part, then the rest. The computer's cursor is
 * always at the end of what it was sent, so that holds wherever the keyboard edits.
 */
private class Connection(
    private val view: View,
    private val typist: Typist,
    private val keyboard: InputMethodManager,
) : BaseInputConnection(view, true) {
    private val field: Editable = Editable.Factory.getInstance().newEditable("")

    /** What the computer has, as far as this field goes. */
    private var sent = ""
    private var batch = 0

    override fun getEditable(): Editable = field

    /** Empties the field. Returns whether there was anything to forget. */
    fun forget(): Boolean {
        val had = field.isNotEmpty() || sent.isNotEmpty()
        removeComposingSpans(field)
        field.clear()
        Selection.setSelection(field, 0)
        sent = ""
        return had
    }

    /** Sends what changed, unless the keyboard is in the middle of a batch. */
    private fun <T> then(result: T): T {
        if (batch == 0) sync()
        return result
    }

    private fun sync() {
        val now = field.toString()
        if (now != sent) {
            val change = edit(sent, now)
            sent = now
            if (change.erase > 0) typist.erase(change.erase)
            if (change.type.isNotEmpty()) typist.type(change.type)
        }
        // A long run of typing needs no more than its last few words for suggestions.
        if (field.length > LONGEST && forget()) {
            view.post { keyboard.restartInput(view) }
            return
        }
        keyboard.updateSelection(
            view,
            Selection.getSelectionStart(field),
            Selection.getSelectionEnd(field),
            getComposingSpanStart(field),
            getComposingSpanEnd(field),
        )
    }

    override fun beginBatchEdit(): Boolean {
        batch++
        return true
    }

    override fun endBatchEdit(): Boolean {
        if (batch > 0) batch--
        if (batch == 0) sync()
        return batch > 0
    }

    override fun setComposingText(text: CharSequence?, newCursorPosition: Int) = then(super.setComposingText(text, newCursorPosition))

    override fun setComposingRegion(start: Int, end: Int) = then(super.setComposingRegion(start, end))

    override fun finishComposingText() = then(super.finishComposingText())

    override fun commitText(text: CharSequence?, newCursorPosition: Int) = then(super.commitText(text, newCursorPosition))

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int) = then(super.deleteSurroundingText(beforeLength, afterLength))

    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int) =
        then(super.deleteSurroundingTextInCodePoints(beforeLength, afterLength))

    override fun setSelection(start: Int, end: Int) = then(super.setSelection(start, end))

    override fun sendKeyEvent(event: KeyEvent): Boolean {
        // Backspace on text the field has takes it out of the field too, which sends it.
        val erasing = event.keyCode == KeyEvent.KEYCODE_DEL && Selection.getSelectionStart(field) > 0
        if (erasing) {
            if (event.action == KeyEvent.ACTION_DOWN) then(super.deleteSurroundingTextInCodePoints(1, 0))
            return true
        }
        if (event.action == KeyEvent.ACTION_DOWN && keyName(event.keyCode) == null && event.getUnicodeChar(event.metaState) > 0) {
            // A character as a key: typed into the field like any other.
            return commitText(String(Character.toChars(event.getUnicodeChar(event.metaState))), 1)
        }
        handled(event, typist)
        return true
    }

    override fun performEditorAction(actionCode: Int): Boolean {
        typist.press("Enter")
        return true
    }

    override fun performContextMenuAction(id: Int) = false

    private companion object {
        const val LONGEST = 2_000
    }
}
