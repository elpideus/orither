package dev.orither.link

import android.content.Context

/** The functions implemented by the `orither-ffi` Rust crate. Bodies are JSON text. */
internal object Native {
    init {
        System.loadLibrary("orither")
    }

    fun interface Listener {
        fun onEvent(json: String)
    }

    fun interface Reply {
        fun onReply(result: String?, error: String?)
    }

    external fun start(context: Context, dataDir: String, name: String, listener: Listener): String
    external fun peers(): String
    external fun join(key: String, reply: Reply)
    external fun unpair(peer: String)
    external fun diagnose(peer: String, reply: Reply)
    external fun networkChanged()
    external fun call(peer: String, feature: String, method: String, body: String, reply: Reply)
    external fun notify(peer: String, feature: String, method: String, body: String)
    external fun respond(handle: Long, ok: Boolean, body: String)
    external fun open(peer: String, feature: String, method: String, body: String, reply: Reply)
    external fun pump(handle: Long, socket: Int)
    external fun pumpOut(handle: Long, socket: Int, peer: String)
    external fun pumpVideo(handle: Long, socket: Int, camera: Boolean)
    external fun receiveVideo(handle: Long, socket: Int)
    external fun addNearby(socket: Int, reply: Reply)
    external fun sendFile(handle: Long, file: Int)
    external fun streamOpen(handle: Long): Boolean
    external fun dropStream(handle: Long)
}
