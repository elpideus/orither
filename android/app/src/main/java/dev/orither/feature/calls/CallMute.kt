package dev.orither.feature.calls

import android.content.Context
import android.media.AudioManager
import android.provider.Settings
import androidx.core.content.edit

/**
 * Keeps the phone's own microphone silent while a computer speaks into a mobile call, or the other
 * person would hear both. As one computer's sound can begin before the other's has ended, the first
 * mutes and the last undoes it. One that was muted before stays so.
 */
internal class CallMute(private val microphone: Microphone) {
    interface Microphone {
        var muted: Boolean

        /** Whether Orither muted it and has not undone that yet. This outlives the app. */
        var ours: Boolean
    }

    private var speaking = 0

    init {
        // The app ended in the middle of a call.
        undo()
    }

    @Synchronized
    fun begin() {
        if (speaking++ > 0 || microphone.muted) return
        microphone.ours = true
        microphone.muted = true
    }

    @Synchronized
    fun end() {
        if (--speaking == 0) undo()
    }

    private fun undo() {
        if (!microphone.ours) return
        microphone.muted = false
        microphone.ours = false
    }
}

internal class PhoneMicrophone(private val context: Context) : CallMute.Microphone {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val memory = context.getSharedPreferences("calls", Context.MODE_PRIVATE)

    override var muted
        get() = audio.isMicrophoneMute
        set(value) {
            audio.isMicrophoneMute = value
        }

    /** A restart of the phone unmutes it by itself, so it is only true until then. */
    override var ours
        get() = memory.getInt(MUTED, NEVER) == starts()
        set(value) = memory.edit(commit = true) { if (value) putInt(MUTED, starts()) else remove(MUTED) }

    private fun starts() = Settings.Global.getInt(context.contentResolver, Settings.Global.BOOT_COUNT, 0)

    private companion object {
        const val MUTED = "muted"
        const val NEVER = -1
    }
}
