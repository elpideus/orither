package dev.orither.feature.input

import android.content.Context
import android.widget.Toast
import dev.orither.R
import dev.orither.feature.Feature
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement

/**
 * A Windows computer says, once each time this phone controls it, that the window in front takes
 * nothing from it: Windows keeps programs that run as administrator to its own mouse and keyboard.
 */
internal class OutOfReach(private val context: Context) : Feature {
    override val id = "input"

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        if (method != "blocked") return
        withContext(Dispatchers.Main) { Toast.makeText(context, R.string.input_blocked, Toast.LENGTH_LONG).show() }
    }
}
