package dev.orither.engine

import java.io.File
import java.security.MessageDigest
import org.json.JSONArray
import org.json.JSONObject

/** Android's default `adb_allowed_connection_time`: a computer's key lapses 7 days after its last USB use. */
const val DEFAULT_KEY_TIMEOUT_MS = 7L * 24 * 60 * 60 * 1000

/**
 * How the phone's debugging stood when the engine started. The engine dies whenever adbd stops,
 * since init kills adbd's whole cgroup and the shell may not leave it, so after a death the app
 * compares this with what it sees then, and with the next engine's, to say why in plain words.
 * Settings read `""` when unset, as many are on phones that never changed them.
 */
data class Debugging(
    /** When the phone started, in wall-clock milliseconds, to tell a restart from a death. */
    val boot: Long,
    /** adbd's pid and start time since boot, so a restarted adbd differs even with the same pid. */
    val adbd: String,
    /** `service.adb.tcp.port`: set by `adb tcpip`, cleared by `adb usb`. Each restarts adbd. */
    val tcpPort: String,
    /** `persist.adb.tls_server.enable`. */
    val tlsServer: String,
    /** `sys.usb.config`, which changes with the USB mode, such as file transfer. */
    val usbConfig: String,
    /** `adb_enabled`: USB debugging. */
    val usb: String,
    /** `adb_wifi_enabled`: Wireless debugging. */
    val wireless: String,
    /** `development_settings_enabled`: Developer options. */
    val developer: String,
    /** `adb_allowed_connection_time` in milliseconds, 0 for never. */
    val timeout: String,
    /** [fingerprint]s of the computers' keys adbd keeps, which "Revoke USB debugging authorizations" empties. */
    val keys: List<String>,
    /** The engine's own cgroup, adbd's, which it shares and cannot leave. */
    val cgroup: String,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("boot", boot)
        .put("adbd", adbd)
        .put("tcpPort", tcpPort)
        .put("tlsServer", tlsServer)
        .put("usbConfig", usbConfig)
        .put("usb", usb)
        .put("wireless", wireless)
        .put("developer", developer)
        .put("timeout", timeout)
        .put("keys", JSONArray(keys))
        .put("cgroup", cgroup)

    companion object {
        fun fromJson(json: JSONObject) = Debugging(
            boot = json.optLong("boot"),
            adbd = json.optString("adbd"),
            tcpPort = json.optString("tcpPort"),
            tlsServer = json.optString("tlsServer"),
            usbConfig = json.optString("usbConfig"),
            usb = json.optString("usb"),
            wireless = json.optString("wireless"),
            developer = json.optString("developer"),
            timeout = json.optString("timeout"),
            keys = json.optJSONArray("keys")?.let { list -> List(list.length(), list::getString) }.orEmpty(),
            cgroup = json.optString("cgroup"),
        )

        /** Reads it all as the shell user, which may see adbd and its keys. Takes a few tens of milliseconds. */
        fun read(): Debugging {
            val adbd = said("pidof", "adbd").split(' ').firstOrNull { it.isNotEmpty() }
            val start = adbd?.let { pid -> runCatching { startTime(File("/proc/$pid/stat").readText()) }.getOrNull() }
            val uptime = runCatching { File("/proc/uptime").readText().substringBefore(' ').toDouble() }.getOrDefault(0.0)
            return Debugging(
                boot = System.currentTimeMillis() - (uptime * 1000).toLong(),
                adbd = if (adbd != null && start != null) "$adbd:$start" else "",
                tcpPort = property("service.adb.tcp.port"),
                tlsServer = property("persist.adb.tls_server.enable"),
                usbConfig = property("sys.usb.config"),
                usb = setting("adb_enabled"),
                wireless = setting("adb_wifi_enabled"),
                developer = setting("development_settings_enabled"),
                timeout = setting("adb_allowed_connection_time"),
                keys = keys(said("dumpsys", "adb")),
                cgroup = runCatching { File("/proc/self/cgroup").readText().trim() }.getOrDefault(""),
            )
        }

        /** The start time in /proc/<pid>/stat, field 22, read after the name, which may hold spaces. */
        fun startTime(stat: String): String = stat.substringAfterLast(')').trim().split(' ').getOrElse(19) { "" }

        /** The keys `dumpsys adb` lists under `user_keys`, one per line, by [fingerprint]. */
        fun keys(dump: String): List<String> {
            val lines = dump.lines()
            val first = lines.indexOfFirst { it.trimStart().startsWith("user_keys=") }
            if (first < 0) return emptyList()
            val listed = mutableListOf(lines[first].substringAfter("user_keys="))
            for (line in lines.drop(first + 1)) {
                val trimmed = line.trim()
                // The next field, or the end of the block.
                if (Regex("""^[a-z_]+=""").containsMatchIn(trimmed) || trimmed.startsWith("}")) break
                listed += trimmed
            }
            return listed.mapNotNull { it.trim().split(' ').firstOrNull()?.takeIf(String::isNotEmpty) }.map(::fingerprint)
        }

        /** A short, stable name for an adb public key: its base64 text, hashed. The computer names its own key the same way. */
        fun fingerprint(key: String): String =
            MessageDigest.getInstance("SHA-256").digest(key.toByteArray()).take(8).joinToString("") { "%02x".format(it) }

        private fun property(name: String) = said("getprop", name)

        /** `cmd settings` is native, unlike the `settings` command that wraps it in a script. */
        private fun setting(name: String) = said("cmd", "settings", "get", "global", name).takeUnless { it == "null" }.orEmpty()

        private fun said(vararg command: String): String = runCatching {
            ProcessBuilder(*command).redirectErrorStream(true).start().run {
                val text = inputStream.bufferedReader().readText()
                waitFor()
                text.trim()
            }
        }.getOrDefault("")
    }
}
