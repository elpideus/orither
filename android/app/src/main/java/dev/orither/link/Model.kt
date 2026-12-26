package dev.orither.link

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient
import kotlinx.serialization.json.JsonElement

@Serializable
data class Device(val name: String, val kind: String)

@Serializable
data class Peer(
    val id: String,
    val device: Device,
    @SerialName("paired_at") val pairedAt: Long,
    val online: Boolean = false,
    val route: String? = null,
    /** What the computer calls itself. The one in [device] is what it is called here, where the person gave it another. */
    @Transient val ownName: String = device.name,
)

/**
 * What stands between this phone and a computer. [reason] is one of the ids of `Reason` in
 * `orither-link`, and a newer link may know more of them. [ok] is whether the two are connected.
 * With `versions`, [older] says whose Orither has to be updated: `this` is the phone's, `other` the
 * computer's.
 */
@Serializable
data class Diagnosis(val reason: String, val ok: Boolean, val older: String? = null)

/** What the Rust side reports. See `Update` in `orither-ffi`. */
@Serializable
internal sealed interface Update {
    @Serializable @SerialName("paired")
    data class Paired(val peer: Peer) : Update

    @Serializable @SerialName("unpaired")
    data class Unpaired(val peer: String) : Update

    @Serializable @SerialName("connected")
    data class Connected(val peer: Peer) : Update

    @Serializable @SerialName("disconnected")
    data class Disconnected(val peer: String) : Update

    @Serializable @SerialName("route")
    data class Route(val peer: String, val route: String) : Update

    @Serializable @SerialName("call")
    data class Call(
        val handle: Long,
        val peer: String,
        val feature: String,
        val method: String,
        val body: JsonElement,
    ) : Update

    @Serializable @SerialName("notice")
    data class Notice(
        val peer: String,
        val feature: String,
        val method: String,
        val body: JsonElement,
    ) : Update

    @Serializable @SerialName("stream")
    data class Stream(
        val handle: Long,
        val peer: String,
        val feature: String,
        val method: String,
        val body: JsonElement,
    ) : Update
}
