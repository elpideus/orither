package dev.orither.feature.helper

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import androidx.core.content.edit
import dev.orither.feature.Features
import java.net.Inet4Address
import java.net.InetAddress
import java.security.MessageDigest
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow

private const val ALLOWED = "familiar"
private const val TOLD = "told"

/** Lists of networks, which outlast the app and a restart of the phone. */
internal interface NetworkLists {
    operator fun get(list: String): Set<String>

    /** On disk when this returns: the phone may go off right after. */
    operator fun set(list: String, networks: Set<String>)
}

/** What Orither knows of each Wi-Fi, by the name [Networks] has for it. */
internal class NetworkMemory(private val lists: NetworkLists) {
    /** Whether Wireless debugging opens on [network] without a question, as far as Orither knows. */
    fun allowed(network: String): Boolean = network in lists[ALLOWED]

    fun learn(network: String, allowed: Boolean) {
        put(ALLOWED, network, allowed)
        // Allowed here now: should that end, as after "Revoke", the person is told once more.
        if (allowed) put(TOLD, network, false)
    }

    /** Whether the person has not been told yet that Orither may not open Wireless debugging on [network]. */
    fun untold(network: String): Boolean = network !in lists[TOLD]

    fun told(network: String) = put(TOLD, network, true)

    /** The word on [network] may come once more: it went before the person did anything about it, or they said yes, though not for good. */
    fun untell(network: String) = put(TOLD, network, false)

    private fun put(list: String, network: String, isIn: Boolean) {
        val networks = lists[list]
        if (network in networks != isIn) lists[list] = if (isIn) networks + network else networks - network
    }
}

/**
 * The Wi-Fi networks where the person allowed Wireless debugging for good, which is what lets the
 * engine come back after a restart. Android remembers them by the access point's address, and from
 * 17 on also by name. An app may read neither, so this tells them apart by what they hand out. Only the engine can look
 * Android's own list up, and corrects this whenever it runs.
 */
internal class Networks(context: Context) {
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val disk = context.getSharedPreferences("helper", Context.MODE_PRIVATE)

    val memory = NetworkMemory(object : NetworkLists {
        override fun get(list: String): Set<String> = disk.getStringSet(list, null).orEmpty()

        override fun set(list: String, networks: Set<String>) = disk.edit(commit = true) { putStringSet(list, networks) }
    })

    /** The Wi-Fi the phone is on, which Wireless debugging needs, or null. */
    @Suppress("DEPRECATION") // allNetworks is the only way to see Wi-Fi that is not the default network.
    fun here(): String? {
        val network = connectivity.allNetworks.firstOrNull {
            val capabilities = connectivity.getNetworkCapabilities(it)
            capabilities != null && capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
                !capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
        } ?: return null
        val link = connectivity.getLinkProperties(network) ?: return null
        val gateways = link.routes.filter { it.isDefaultRoute }.mapNotNull { it.gateway }
        val others = listOfNotNull(link.interfaceName, link.domains, dhcpServer(link))
        return named(steady(gateways), others)
    }

    /** Says whenever the phone joins or leaves a Wi-Fi, or learns more of the one it is on. */
    fun changes(): Flow<Unit> = callbackFlow {
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onLinkPropertiesChanged(network: Network, properties: LinkProperties) {
                trySend(Unit)
            }

            override fun onLost(network: Network) {
                trySend(Unit)
            }
        }
        val wifi = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET).build()
        connectivity.registerNetworkCallback(wifi, callback)
        awaitClose { connectivity.unregisterNetworkCallback(callback) }
    }

    private fun dhcpServer(link: LinkProperties): String? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) link.dhcpServerAddress?.hostAddress else null
}

/** The IPv4 gateways if there are any: those of IPv6 come a moment after a phone joins, and would make another network of it. */
internal fun steady(gateways: List<InetAddress>): List<InetAddress> = gateways.filterIsInstance<Inet4Address>().ifEmpty { gateways }

internal fun named(gateways: List<InetAddress>, others: List<String>): String {
    val traits = gateways.mapNotNull { it.hostAddress } + others
    val digest = MessageDigest.getInstance("SHA-256").digest(traits.sorted().joinToString("\n").toByteArray())
    return digest.take(8).joinToString("") { "%02x".format(it) }
}

/** The tap on the notice that the engine cannot start on this Wi-Fi. */
class AllowHereReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = Features.helper.allowHere()
}
