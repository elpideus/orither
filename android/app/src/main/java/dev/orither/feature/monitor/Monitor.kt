package dev.orither.feature.monitor

import dev.orither.feature.Feature
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull

/**
 * The Wireless Monitor's messages from the computer. The monitor itself is
 * [MonitorActivity], which the person opens; the computer says when it ended one, and why
 * the pictures of a monitor or of its screens ([ScreenViewer]) cannot start:
 * `failed {kind, session, why}`, `kind` being `monitor` or `screens`. Another computer may have
 * one here too, so each word is only for the session it names, of the computer that says it.
 */
class Monitor : Feature {
    override val id = MonitorActivity.ID

    override suspend fun notice(method: String, body: JsonElement, peer: String) {
        val fields = body as? JsonObject ?: return
        val session = fields["session"]?.jsonPrimitive?.longOrNull ?: return
        when (method) {
            "ended" -> MonitorActivity.each(peer, session) { finish() }
            "failed" -> {
                val why = fields["why"]?.jsonPrimitive?.contentOrNull ?: return
                when (fields["kind"]?.jsonPrimitive?.contentOrNull) {
                    "screens" -> ScreenViewer.current?.refused(peer, session, why)
                    else -> MonitorActivity.each(peer, session) { failed(why) }
                }
            }
        }
    }
}
