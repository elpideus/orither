package dev.orither.feature.input

/**
 * Ctrl, Shift, Alt and Super on the phone's own row of keys, held the way a keyboard's are: what a
 * finger holds is held on the computer, and comes up when the finger lifts.
 *
 * - Super goes down the moment it is touched, so a tap is a press and a release, which opens
 *   the start menu or the launcher, and holding it while typing or clicking is a shortcut.
 * - The others go down as soon as anything else goes out while they are held: a key, text,
 *   a click, motion. A quick tap with nothing else is not sent at all and only arms the key
 *   for the next one, as Shift does on a phone keyboard ([tap]). Held longer alone, they are
 *   pressed and released when let go, as a keyboard's would be.
 *
 * [key] sends a key down or up. Times are in milliseconds, from any one clock.
 */
class Held(private val key: (name: String, down: Boolean) -> Unit, private val tap: (name: String) -> Unit) {
    /** The keys a finger is on now. */
    var keys = emptySet<String>()
        private set

    /** Those the computer has down. */
    private val down = mutableSetOf<String>()
    private val since = mutableMapOf<String, Long>()

    fun press(name: String, time: Long) {
        if (name in keys) return
        keys = keys + name
        since[name] = time
        if (name == RemoteInput.META) putDown(name)
    }

    /** Puts every held key down on the computer before something else goes out with them. */
    fun flush() {
        for (name in keys) if (name !in down) putDown(name)
    }

    fun release(name: String, time: Long) {
        if (name !in keys) return
        keys = keys - name
        val start = since.remove(name) ?: time
        when {
            down.remove(name) -> key(name, false)
            time - start <= TAP_MS -> tap(name)
            else -> {
                key(name, true)
                key(name, false)
            }
        }
    }

    /** The keys are going away: nothing may stay down on the computer. */
    fun releaseAll() {
        down.forEach { key(it, false) }
        down.clear()
        keys = emptySet()
        since.clear()
    }

    /** Whether the computer has [name] down because a finger holds it. */
    fun isDown(name: String) = name in down

    private fun putDown(name: String) {
        down += name
        key(name, true)
    }

    companion object {
        /** A touch this short with nothing else going out is a tap. */
        const val TAP_MS = 300L
    }
}
