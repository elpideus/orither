package dev.orither.feature.monitor

import dev.orither.feature.Feature
import kotlinx.serialization.json.JsonElement

/**
 * The Wireless Monitor's messages from the computer. The monitor itself is
 * [MonitorActivity], which the person opens; the computer only says when it ended one.
 */
class Monitor : Feature {
    override val id = MonitorActivity.ID

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        if (method == "ended") MonitorActivity.open?.let { it.runOnUiThread { it.finish() } }
    }
}
