package dev.orither

import android.app.NotificationManager
import android.content.Context
import android.content.SharedPreferences
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import dev.orither.feature.helper.KeyLimit
import dev.orither.feature.helper.WIRELESS
import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files

private const val TAG = "Orither"

/** In the app's files: what is there is of 0.7.0 or later, and stays. */
private const val MARK = "data-form"

/** Who this phone is and the computers it knows, the engine's secret, the key of the phone's own adb, and WhatsApp's chats. */
private val FILES = listOf("link", "engine.secret", "adb", "whatsapp.json")

/** The app's settings and what it noted, by the names they have for Android. */
private val SETTINGS = listOf(
    "access", "hardware", "helper", "key-limit", "nearby", "offers", "own-adb", "switched", "switches", "ui", "watch",
)

/** Whether the person has Orither's button in Quick Settings, which stays there and which Android says once, and the computer used last. */
private const val TILE = "handoff"
private const val LAST_COMPUTER = "last"

/**
 * The clean start: 0.7.0 begins like a first installation. As it first runs over what an older version
 * left, the computers this phone knew, their keys and all settings go, once. It runs before anything else
 * of the app does, so also before a setup over a cable that has just updated the app links the new computer.
 *
 * What it deletes is in the lists above and in [Place.passing], all in the app's own folder. What Android
 * was asked for stays granted, and nothing that a person saved or received is in that folder. [MARK] comes
 * last: a start that ended in the middle is begun again by the next one, before anything else.
 */
internal class CleanStart(private val place: Place) {
    /** What it reaches of the phone. */
    interface Place {
        val files: File

        /** Folders of which nothing is kept for good: copies on their way, and what was sent lately. */
        val passing: List<File>

        fun settings(name: String): SharedPreferences

        fun forget(name: String)

        /** Undoes in Android what the older version was in the middle of, or kept changed for its computers. */
        fun putBack()
    }

    /** Returns whether this was the one. */
    fun begin(): Boolean {
        val mark = File(place.files, MARK)
        if (mark.exists()) return false
        // It goes by the notes that go next.
        place.putBack()
        SETTINGS.forEach(place::forget)
        place.settings(TILE).edit(commit = true) { remove(LAST_COMPUTER) }
        FILES.forEach { remove(File(place.files, it)) }
        place.passing.forEach { folder -> folder.listFiles()?.forEach(::remove) }
        // With the phone's storage full that fails, which is no reason not to start.
        runCatching { finish() }
        return true
    }

    /**
     * Writes [MARK] if it is not there yet. Whoever is about to keep something for good calls this
     * first, as the next start deletes it otherwise. Fails while the phone's storage is full.
     */
    fun finish() {
        val mark = File(place.files, MARK)
        if (!mark.exists()) write(mark)
    }

    private fun remove(file: File) {
        val path = file.toPath()
        // A link goes, and what it leads to stays.
        if (!Files.isSymbolicLink(path)) file.listFiles()?.forEach(::remove)
        // On what is left of the older version nothing may start.
        Files.deleteIfExists(path)
    }

    /** There whole or not at all, also after the battery ran out. */
    private fun write(mark: File) {
        val part = File(place.files, "$MARK.part")
        FileOutputStream(part).use {
            it.write("1\n".toByteArray())
            it.fd.sync()
        }
        check(part.renameTo(mark)) { "$mark cannot be written" }
    }

    companion object {
        fun begin(app: Context) {
            if (CleanStart(OnPhone(app)).begin()) Log.i(TAG, "nothing of an older Orither is left, if there was one")
        }

        fun finish(app: Context) = CleanStart(OnPhone(app)).finish()
    }
}

private class OnPhone(private val app: Context) : CleanStart.Place {
    override val files: File = app.filesDir
    override val passing = listOf(app.cacheDir, app.noBackupFilesDir)

    override fun settings(name: String): SharedPreferences = app.getSharedPreferences(name, Context.MODE_PRIVATE)

    override fun forget(name: String) {
        // First empty and on disk, or a change still on its way there would bring the file back.
        settings(name).edit(commit = true) { clear() }
        app.deleteSharedPreferences(name)
    }

    override fun putBack() {
        KeyLimit(app).release()
        // Turned on for a moment to start the engine, and the update came before it was turned off.
        if (settings("helper").getInt("before", -1) == 0) runCatching { Settings.Global.putInt(app.contentResolver, WIRELESS, 0) }
        // They speak of computers this phone no longer knows.
        app.getSystemService(NotificationManager::class.java).cancelAll()
    }
}
