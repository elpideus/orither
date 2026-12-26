package dev.orither.feature.capture

import android.os.ParcelFileDescriptor
import android.system.Os
import android.system.OsConstants
import dev.orither.feature.access.Switches
import dev.orither.feature.control.passes
import kotlin.concurrent.thread

/**
 * Puts the person's [switches] between a computer's window and the engine's scrcpy [server]:
 * touches and typing that are turned off never reach it, from the moment they are. The returned
 * end is the one to give to the link.
 */
internal fun guarded(server: ParcelFileDescriptor, switches: Switches): ParcelFileDescriptor {
    val (mine, theirs) = ParcelFileDescriptor.createSocketPair()
    val back = ParcelFileDescriptor.dup(server.fileDescriptor)
    val mineBack = ParcelFileDescriptor.dup(mine.fileDescriptor)
    thread(name = "steering", isDaemon = true) {
        ParcelFileDescriptor.AutoCloseOutputStream(server).use { output ->
            ParcelFileDescriptor.AutoCloseInputStream(mine).use { input ->
                runCatching {
                    val messages = MessageReader(input)
                    while (true) {
                        val next = messages.next() ?: break
                        if (switches.passes(next.message)) output.write(next.bytes)
                    }
                }
                back.end()
                mineBack.end()
            }
        }
    }
    thread(name = "steering back", isDaemon = true) {
        ParcelFileDescriptor.AutoCloseInputStream(back).use { input ->
            ParcelFileDescriptor.AutoCloseOutputStream(mineBack).use { output ->
                runCatching { input.copyTo(output) }
                back.end()
                mineBack.end()
            }
        }
    }
    return theirs
}

/** Ends the connection for everyone who has a hand on it. Closing one hand would leave the others waiting. */
internal fun ParcelFileDescriptor.end() {
    runCatching { Os.shutdown(fileDescriptor, OsConstants.SHUT_RDWR) }
}
