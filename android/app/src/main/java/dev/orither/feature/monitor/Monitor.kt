package dev.orither.feature.monitor

import dev.orither.feature.Feature
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * The Wireless Monitor's messages from the computer. The monitor itself is
 * [MonitorActivity], which the person opens; the computer says when it ended one, and why
 * the pictures of a monitor or of its screens ([ScreenViewer]) cannot start:
 * `failed {kind, session, why}`, `kind` being `monitor` or `screens`.
 */
class Monitor : Feature {
    override val id = MonitorActivity.ID

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        when (method) {
            "ended" -> MonitorActivity.open?.let { it.runOnUiThread { it.finish() } }
            "failed" -> {
                val fields = body.jsonObject
                val why = fields["why"]?.jsonPrimitive?.contentOrNull ?: return
                when (fields["kind"]?.jsonPrimitive?.contentOrNull) {
                    "screens" -> ScreenViewer.current?.refused(why)
                    else -> MonitorActivity.open?.let { it.runOnUiThread { it.failed(why) } }
                }
            }
        }
    }
}
