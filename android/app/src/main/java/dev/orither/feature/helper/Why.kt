package dev.orither.feature.helper

import dev.orither.engine.Debugging

/**
 * Why the engine stopped, as far as the phone can tell. The engine dies whenever adbd stops, and
 * these are the ways that happens with the phone still on, most likely first. The ids travel to
 * the computer, which words them for the person.
 */
internal enum class Why(val id: String) {
    /** Developer options were turned off, which turns both kinds of debugging off. */
    DEVELOPER_OPTIONS("developer-options"),

    /** USB debugging was turned off. */
    USB_DEBUGGING("usb-debugging"),

    /** A computer ran `adb tcpip`, as some tools do to go wireless. adbd restarts for it. */
    TO_NETWORK("tcpip"),

    /** A computer ran `adb usb`, which undoes that and restarts adbd too. */
    TO_USB("usb"),

    /** The USB mode changed, such as to file transfer, which restarts adbd on some phones. */
    USB_MODE("usb-mode"),

    /** adbd restarted for a reason the phone cannot see: "Revoke USB debugging authorizations", or debugging off and on. */
    RESTARTED("restarted"),

    /** adbd kept running, so the engine itself stopped. */
    STOPPED("stopped"),
    ;

    companion object {
        /** A phone restart shows as a new boot time. Clocks get adjusted, so a little slack. */
        private const val SAME_BOOT_MS = 60_000L

        fun sameBoot(a: Debugging, b: Debugging) = Math.abs(a.boot - b.boot) < SAME_BOOT_MS

        /**
         * The first guess, right after the death, from what an app may read: the switches. adbd's own
         * state is the shell's to see, so the rest waits for the next engine ([after]).
         */
        fun at(before: Debugging, usb: String, developer: String): Why = when {
            developer == "0" && before.developer != "0" -> DEVELOPER_OPTIONS
            usb == "0" && before.usb != "0" -> USB_DEBUGGING
            else -> RESTARTED
        }

        /** The better answer, once the next engine said how debugging stands now. */
        fun after(guess: Why, before: Debugging, after: Debugging): Why {
            if (guess == DEVELOPER_OPTIONS || guess == USB_DEBUGGING) return guess
            if (before.adbd.isNotEmpty() && before.adbd == after.adbd) return STOPPED
            val wasNetwork = before.tcpPort.isPort()
            return when {
                after.tcpPort.isPort() && after.tcpPort != before.tcpPort -> TO_NETWORK
                wasNetwork && !after.tcpPort.isPort() -> TO_USB
                before.usbConfig.isNotEmpty() && after.usbConfig.isNotEmpty() && before.usbConfig != after.usbConfig -> USB_MODE
                else -> guess
            }
        }

        private fun String.isPort() = toIntOrNull()?.let { it > 0 } == true
    }
}
