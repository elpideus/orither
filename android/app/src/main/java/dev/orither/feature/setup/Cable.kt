package dev.orither.feature.setup

import dev.orither.feature.access.What

/** The users Android names for `adb shell` and for a rooted one. */
private val SHELL = setOf(2000, 0)

/**
 * What a computer setting this phone up over its cable may ask, in adb's shell:
 *
 * - `link <key>` links that computer, which made the key for this phone on this cable. It fails with
 *   [LOCKED] while the phone is locked: a computer allowed once and for all could otherwise link a
 *   phone that only came to charge, with nobody looking.
 * - `access` answers what works now, as `access/list` does, with every need that is met in
 *   `granted`, to check what each step turned on.
 * - `turn-off <ids, with commas>` turns off things the person unticked on the computer, and answers
 *   those it changed. Nothing here turns one on again: that takes a tap on the phone.
 *
 * Android names the caller, so no web page and no app can pose as the cable: whoever runs adb here
 * was allowed to on this phone's own screen.
 */
internal class Cable(
    private val locked: () -> Boolean,
    private val link: (key: String) -> String,
    private val access: () -> String,
    /** Turns these off, and returns those that were on. */
    private val turnOff: (Set<What>) -> Set<What>,
) {
    fun answer(caller: Int, method: String, argument: String?): String {
        if (caller !in SHELL) throw SecurityException("only adb's shell may call this")
        return when (method) {
            LINK -> {
                requireNotNull(argument) { "with which key?" }
                check(!locked()) { LOCKED }
                link(argument)
            }
            ACCESS -> access()
            TURN_OFF -> turnOff(things(requireNotNull(argument) { "turn what off?" })).joinToString(",") { it.id }
            else -> throw UnsupportedOperationException("no method $method")
        }
    }

    /** Every one of [ids], or none: a computer that misspells one has not done what the person asked. */
    private fun things(ids: String): Set<What> = ids.split(',').map(String::trim).mapTo(LinkedHashSet()) {
        requireNotNull(What.of(it)) { "nothing on the phone is called $it" }
    }

    companion object {
        const val LINK = "link"
        const val ACCESS = "access"
        const val TURN_OFF = "turn-off"

        /** What `link` fails with while the phone is locked. The computer knows it by this word. */
        const val LOCKED = "locked"
        val METHODS = listOf(LINK, ACCESS, TURN_OFF)
    }
}
