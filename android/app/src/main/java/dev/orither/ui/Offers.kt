package dev.orither.ui

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** What every computer takes, whatever its system. */
internal val ALWAYS_OFFERED = setOf(Tool.TRACKPAD, Tool.CLIPBOARD, Tool.FILES)

/** What each computer said it takes, kept over restarts, so that a page has all its parts before the computer answers. */
internal class Offers(context: Context) {
    private val store = context.getSharedPreferences("offers", Context.MODE_PRIVATE)
    private val current = MutableStateFlow(
        store.all.mapValues { (_, names) -> (names as? Set<*>).orEmpty().mapNotNullTo(HashSet()) { name -> Tool.entries.firstOrNull { it.name == name } } as Set<Tool> },
    )
    val all: StateFlow<Map<String, Set<Tool>>> = current

    fun keep(computer: String, tools: Set<Tool>) {
        if (current.value[computer] == tools) return
        current.value += computer to tools
        store.edit { putStringSet(computer, tools.mapTo(HashSet()) { it.name }) }
    }
}
