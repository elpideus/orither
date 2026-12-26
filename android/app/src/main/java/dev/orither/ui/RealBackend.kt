package dev.orither.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Process
import android.os.SystemClock
import androidx.annotation.StringRes
import dev.orither.R
import dev.orither.feature.Features
import dev.orither.feature.access.Item
import dev.orither.feature.access.Need
import dev.orither.feature.access.Use
import dev.orither.feature.access.What
import dev.orither.feature.access.inUse
import dev.orither.feature.clipboard.copied
import dev.orither.feature.hardware.Stop
import dev.orither.feature.helper.Why
import dev.orither.feature.monitor.MonitorActivity
import dev.orither.feature.monitor.ScreenViewer
import dev.orither.feature.monitor.ScreensActivity
import dev.orither.feature.share.ShareActivity
import dev.orither.feature.share.CONNECTS_WITHIN_MS
import dev.orither.feature.share.Shared
import dev.orither.feature.share.Sharing
import dev.orither.link.Link
import dev.orither.link.Peer
import dev.orither.ui.guide.pagesFor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.fold
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** The app itself, as the screens see it. One for all of them, since it follows what goes on. */
internal class RealBackend private constructor(private val context: Context) : Backend {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** The link needs a moment to start. What it knew the last time shows until then. */
    private val before = if (Link.ready.value) null else Link.before(context)
    private val known = Offers(context)

    override val ready: StateFlow<Boolean> =
        if (before != null) MutableStateFlow(true) else Link.ready

    @OptIn(ExperimentalCoroutinesApi::class)
    override val computers: StateFlow<List<Peer>> = Link.ready
        .flatMapLatest { if (it) Link.peers else flowOf(before.orEmpty()) }
        .stateIn(scope, SharingStarted.Eagerly, before ?: Link.peers.value)

    override val connecting: StateFlow<Boolean> = flow {
        Link.ready.first { it }
        delay(Process.getStartElapsedRealtime() + CONNECTS_WITHIN_MS - SystemClock.elapsedRealtime())
        emit(false)
    }.stateIn(scope, SharingStarted.Eagerly, SystemClock.elapsedRealtime() < Process.getStartElapsedRealtime() + CONNECTS_WITHIN_MS)

    override val offers get() = known.all

    init {
        // Each computer says anew what it takes whenever it comes: it may have been updated.
        scope.launch {
            Link.peers.map { all -> all.filter { it.online }.mapTo(HashSet()) { it.id } }.distinctUntilChanged()
                .fold(emptySet<String>()) { there, now ->
                    (now - there).forEach { launch { ask(it) } }
                    now
                }
        }
    }

    override val plug get() = plugs(context)
    override fun unlink(computer: String) {
        scope.launch { Link.unpair(computer) }
    }

    override suspend fun diagnose(computer: String): Finding {
        val said = withTimeoutOrNull(ANSWERS_WITHIN_MS) { runCatching { Link.diagnose(computer) }.getOrNull() }
        val networks = context.getSystemService(ConnectivityManager::class.java)
        val network = networks.getNetworkCapabilities(networks.activeNetwork)
        return findingFor(
            reason = said?.reason,
            older = said?.older,
            network = network != null,
            signIn = network?.hasCapability(NetworkCapabilities.NET_CAPABILITY_CAPTIVE_PORTAL) == true,
            internet = network?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true,
        )
    }

    override fun hurry() {
        // Before that it is on its way anyway.
        if (Link.ready.value) Link.networkChanged()
    }

    override val access: StateFlow<List<Item>> = Features.works.now.map { it.items }
        .stateIn(scope, SharingStarted.Eagerly, Features.works.now.value.items)

    /** Some features begin only once they are allowed, so they all hear of it. */
    override fun lookAgain() = Features.allowed()
    override fun returned(need: String) {
        Features.works.phone.returned(need)
        Features.works.look()
    }
    override fun allowHere() = Features.helper.allowHere()
    override val checkingNetwork get() = Features.helper.checkingHere
    override val refusedOnce get() = Features.works.phone.refused
    override val accessibilityOn get() = Features.works.phone.turnedOn
    override fun allow(what: What, on: Boolean) = Features.works.allow(what, on)
    override val clipboardKeptFrom get() = Features.switches.clipboardKeptFrom
    override fun shareClipboard(computer: String, on: Boolean) = Features.works.shareClipboard(computer, on)

    override val ownNeeds: List<String>
        get() = listOfNotNull(
            Manifest.permission.POST_NOTIFICATIONS.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU },
            Manifest.permission.BLUETOOTH_CONNECT.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.S },
        ).filter { context.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }.map(Need::permission)

    override fun pages(need: String): List<Intent> = pagesFor(context, need)

    private suspend fun ask(computer: String) {
        val takes = mapOf(Tool.SCREENS to ScreenViewer.ID, Tool.SECOND_SCREEN to MonitorActivity.ID)
            .filterValues { supports(computer, it) }.keys
        // One that left while it was asked has not said no.
        if (computers.value.any { it.id == computer && it.online }) known.keep(computer, takes + ALWAYS_OFFERED)
    }

    /** Whether the computer has [feature], as it says itself. Other systems say nothing. */
    private suspend fun supports(computer: String, feature: String): Boolean = runCatching {
        Link.call(computer, feature, "offer").jsonObject["supported"]?.jsonPrimitive?.booleanOrNull == true
    }.getOrDefault(false)

    override fun open(context: Context, tool: Tool, computer: String) = when (tool) {
        Tool.SCREENS -> ScreensActivity.start(context, computer)
        Tool.SECOND_SCREEN -> MonitorActivity.start(context, computer)
        Tool.TRACKPAD, Tool.FILES, Tool.CLIPBOARD -> Unit
    }

    override val uses get() = inUse.now
    override fun stop(use: Use) = inUse.stop(use)
    override val stopped get() = Features.hardware.stopped
    override fun allowAgain(stop: Stop) = Features.hardware.allow { it == stop }
    override val sent get() = Sharing.of(context).sent
    override fun forgetSent() = Sharing.of(context).forgetSent()

    override fun unsend(later: String, copy: String?) = Sharing.of(context).unsend(later, copy)

    override fun send(context: Context, files: List<Uri>, computer: String) {
        val peer = computers.value.firstOrNull { it.id == computer } ?: return
        Sharing.of(context).send(Shared(files), peer)
        context.startActivity(ShareActivity.watch(context))
    }

    override fun sendClipboard(computer: String): Int {
        val copy = copied(context) ?: return R.string.clip_nothing
        return Sharing.of(context).sendCopied(copy, computer)
    }

    private val own get() = Features.helper.own
    private val limits = MutableStateFlow(limitOff())

    override val alone: StateFlow<Alone> = Features.helper.watch.let { watch ->
        combine(own.state, watch.stopped, limits, watch.running, Features.helper.keptFrom) { _, _, _, _, _ -> aloneNow() }.stateIn(scope, SharingStarted.Eagerly, aloneNow())
    }

    private fun aloneNow(): Alone {
        val state = own.state.value
        val watch = Features.helper.watch
        val runs = watch.running.value
        val lacksDeveloper = !runs && Features.helper.keptFrom.value == Need.DEVELOPER
        return Alone(
            supported = own.supported,
            ready = state.paired,
            lacksDeveloper = lacksDeveloper,
            comesBack = !lacksDeveloper && (state.paired || Features.recovers()),
            waiting = state.waiting,
            working = state.working,
            running = runs,
            problem = state.problem ?: watch.stopped.value?.takeIf { !runs }?.let { words(it.why) },
            limitOff = limits.value,
        )
    }

    private fun limitOff() = Features.helper.limit.let { it.isOff || it.owesNotice }

    override fun setUpAlone(context: Context) {
        if (own.beginPairing()) context.startActivity(own.wirelessDebugging())
    }

    override fun startAlone() = own.startAsked()

    override fun keepLimit() {
        limits.value = false
        scope.launch(Dispatchers.IO) { Features.helper.limit.keep() }
    }

    companion object {
        @Volatile private var only: RealBackend? = null

        fun of(context: Context): RealBackend =
            only ?: synchronized(this) { only ?: RealBackend(context.applicationContext).also { only = it } }
    }
}

@StringRes
private fun words(why: Why): Int = when (why) {
    Why.DEVELOPER_OPTIONS -> R.string.why_developer_options
    Why.USB_DEBUGGING -> R.string.why_usb_debugging
    Why.TO_NETWORK -> R.string.why_tcpip
    Why.TO_USB -> R.string.why_usb
    Why.USB_MODE -> R.string.why_usb_mode
    Why.RESTARTED -> R.string.why_restarted
    Why.STOPPED -> R.string.why_stopped
}

private const val ANSWERS_WITHIN_MS = 6_000L

/** How long after a start a computer that is there has answered, also over a slow network. */

/**
 * Puts together what the link found ([reason], an id of `Reason` in `orither-link`, or null when it
 * found out nothing; [older] as in `Diagnosis`) and what Android knows of this phone's network.
 */
internal fun findingFor(reason: String?, older: String?, network: Boolean, signIn: Boolean, internet: Boolean): Finding = when {
    reason == "fine" -> Finding.FINE
    reason == "indirect" -> Finding.INDIRECT
    reason == "kept_apart" -> Finding.KEPT_APART
    // The computer said so itself, whatever the network is like.
    reason == "versions" -> when (older) {
        "this" -> Finding.OLD_HERE
        "other" -> Finding.OLD_THERE
        else -> Finding.VERSIONS
    }
    !network -> Finding.NO_NETWORK
    signIn -> Finding.SIGN_IN
    // Something out there answered the link, so there is internet, also where Android has not seen it yet.
    reason == "no_servers" -> Finding.NO_SERVERS
    reason == "no_answer" -> Finding.NO_ANSWER
    reason == "no_internet" || !internet -> Finding.NO_INTERNET
    else -> Finding.NOT_KNOWN
}
