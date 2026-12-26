package dev.orither.feature.helper

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.Socket
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.flatMapMerge
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

private const val DISCOVER_WITHIN_MS = 15_000L
private const val PROBE_MS = 1_000
private const val RESOLVE_EVERY_MS = 300L

/**
 * Finds the ports of this phone's own Wireless debugging. adbd takes a new port each time, and
 * announces it only to the network, so this listens for its announcements and keeps those from
 * the phone's own addresses that answer on loopback.
 */
internal class AdbServices(context: Context) {
    private val nsd = context.getSystemService(NsdManager::class.java)

    /** The port of adbd's [type] service on this phone, or null when none answers in time. */
    @OptIn(ExperimentalCoroutinesApi::class)
    @Suppress("DEPRECATION") // NsdServiceInfo.host: its replacement needs Android 14.
    suspend fun find(type: String, within: Long = DISCOVER_WITHIN_MS): Int? = withTimeoutOrNull(within) {
        val own = ownAddresses()
        services(type)
            // Turned off and on again, adbd has the same name and another port, and Android names it only once.
            .flatMapMerge { found -> flow { while (true) { emit(resolve(found)); delay(RESOLVE_EVERY_MS) } } }
            .filterNotNull()
            .firstOrNull { it.host?.hostAddress?.substringBefore('%') in own && answers(it.port) }
            ?.port
    }

    private fun services(type: String): Flow<NsdServiceInfo> = callbackFlow {
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(service: NsdServiceInfo) {
                trySend(service)
            }

            override fun onStartDiscoveryFailed(type: String, code: Int) {
                close()
            }

            override fun onDiscoveryStarted(type: String) {}

            override fun onDiscoveryStopped(type: String) {}

            override fun onServiceLost(service: NsdServiceInfo) {}

            override fun onStopDiscoveryFailed(type: String, code: Int) {}
        }
        nsd.discoverServices(type, NsdManager.PROTOCOL_DNS_SD, listener)
        awaitClose { runCatching { nsd.stopServiceDiscovery(listener) } }
    }

    // The replacement, registerServiceInfoCallback, needs Android 14.
    @Suppress("DEPRECATION")
    private suspend fun resolve(service: NsdServiceInfo): NsdServiceInfo? = suspendCancellableCoroutine { waiting ->
        nsd.resolveService(
            service,
            object : NsdManager.ResolveListener {
                override fun onServiceResolved(info: NsdServiceInfo) = waiting.resume(info)

                override fun onResolveFailed(info: NsdServiceInfo, code: Int) = waiting.resume(null)
            },
        )
    }

    /** An announcement can outlive the adbd that made it. */
    suspend fun answers(port: Int) = withContext(Dispatchers.IO) {
        runCatching { Socket().use { it.connect(InetSocketAddress(InetAddress.getLoopbackAddress(), port), PROBE_MS) } }
            .isSuccess
    }

    private fun ownAddresses(): Set<String> = NetworkInterface.getNetworkInterfaces()?.toList().orEmpty()
        .flatMap { it.inetAddresses.toList() }
        .mapNotNull { it.hostAddress?.substringBefore('%') }
        .toSet()

    companion object {
        /** Where adbd takes connections from keys it trusts. */
        const val CONNECT = "_adb-tls-connect._tcp"

        /** Where adbd waits for a pairing code, only while Settings shows the code. */
        const val PAIRING = "_adb-tls-pairing._tcp"
    }
}
