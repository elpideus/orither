package dev.orither.ui

import android.annotation.SuppressLint
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.edit

/** What the screens remember between visits. The rest of the app only tells it what a cable did. */
internal class Memory(context: Context, name: String = "ui") {
    private val store = context.getSharedPreferences(name, Context.MODE_PRIVATE)

    /** What the person chose to leave off in the guide: Home does not bring it up again. */
    var skipped by mutableStateOf(store.getStringSet("skipped", null).orEmpty().toSet())
        private set

    /** The computer that was just linked, until the person has seen it. */
    var arrived by mutableStateOf(store.getString("arrived", null))
        private set

    /** Whether a computer has set this phone up over a cable: what is still off then is for the person. */
    var cabled by mutableStateOf(store.getBoolean("cabled", false))
        private set

    /** The computer the person picked to use, while several are linked. */
    var picked by mutableStateOf(store.getString("picked", null))
        private set

    fun skip(needs: Collection<String>) {
        skipped = skipped + needs
        store.edit { putStringSet("skipped", skipped) }
    }

    /** [needs] are wanted after all. */
    fun want(needs: Collection<String>) {
        if (needs.none { it in skipped }) return
        skipped = skipped - needs.toSet()
        store.edit { putStringSet("skipped", skipped) }
    }

    /** [computer] was linked: it is the first thing the person sees when Orither shows next, or now. */
    fun welcome(computer: String) {
        arrived = computer
        store.edit { putString("arrived", computer) }
    }

    /** The person has seen [arrived], which is the computer they use from now on. */
    fun welcomed() {
        arrived?.let(::pick)
        arrived = null
        store.edit { remove("arrived") }
    }

    fun setUpByCable() {
        if (cabled) return
        cabled = true
        store.edit { putBoolean("cabled", true) }
    }

    fun pick(computer: String) {
        picked = computer
        store.edit { putString("picked", computer) }
    }

    companion object {
        // It keeps the app's own context, which is as long-lived as it is.
        @SuppressLint("StaticFieldLeak")
        private var one: Memory? = null

        /** One for the whole app, so that what one screen learns, or a cable, all of them know. */
        @Synchronized
        fun of(context: Context): Memory = one ?: Memory(context.applicationContext).also { one = it }
    }
}

internal val LocalMemory = staticCompositionLocalOf<Memory> { error("no memory") }
