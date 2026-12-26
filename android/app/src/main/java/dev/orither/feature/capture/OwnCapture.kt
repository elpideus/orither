package dev.orither.feature.capture

import android.os.ParcelFileDescriptor

/** Something of the phone on its way to a computer that this app captures itself, in the form scrcpy's server gives it. */
internal interface OwnCapture {
    /** The computer's end of one of its streams. */
    fun attach(channel: Int): ParcelFileDescriptor

    /** Ends it. Does nothing the second time. */
    fun close()
}
