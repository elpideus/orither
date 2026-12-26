package dev.orither.feature.files

import android.content.Context
import androidx.core.content.edit
import java.io.File

private const val LIST = "halves"

/** Made once, as the app starts, when none is on its way: what is listed then was left by an app that was ended. */
internal class HalvesOnDisk(context: Context) : Halves {
    private val disk = context.getSharedPreferences("files", Context.MODE_PRIVATE)

    init {
        for (half in list().map(::File)) {
            half.delete()
            // On a card that is out it goes another time.
            if (half.parentFile?.isDirectory == true && !half.exists()) remove(half)
        }
    }

    /** On disk before the file is there. */
    @Synchronized
    override fun add(half: File) = disk.edit(commit = true) { putStringSet(LIST, list() + half.path) }

    @Synchronized
    override fun remove(half: File) = disk.edit { putStringSet(LIST, list() - half.path) }

    private fun list(): Set<String> = disk.getStringSet(LIST, null).orEmpty()
}
