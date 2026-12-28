package dev.orither.stage

import android.Manifest
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import dev.orither.R
import dev.orither.feature.access.Item
import dev.orither.feature.access.Need
import dev.orither.feature.access.State
import dev.orither.feature.access.Use
import dev.orither.feature.access.What
import dev.orither.feature.hardware.Stop
import dev.orither.feature.share.Before
import dev.orither.feature.share.End
import dev.orither.feature.share.Lot
import dev.orither.feature.share.Sent
import dev.orither.link.Device
import dev.orither.link.Peer
import dev.orither.ui.Alone
import dev.orither.ui.Backend
import dev.orither.ui.Finding
import dev.orither.ui.Memory
import dev.orither.ui.Plug
import dev.orither.ui.Tool
import java.util.Calendar
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** A phone and its computers that can be in any state, and that do what they are told, for looking at the screens. */
internal class FakeBackend : Backend {
    override val ready = MutableStateFlow(true)
    override val computers = MutableStateFlow(listOf(peer("a", "Studio PC", "local")))
    override val connecting = MutableStateFlow(false)
    override val plug = MutableStateFlow(Plug.OUT)
    override val access = MutableStateFlow(phone())
    override val alone = MutableStateFlow(Alone(supported = true, comesBack = true, running = true))
    override var ownNeeds = emptyList<String>()
    override fun allowHere() {
        done(Need.NETWORK)
        startAlone()
    }
    override val checkingNetwork = MutableStateFlow(false)
    override var refusedOnce = false
    override var accessibilityOn = false

    /** What a check of the connection finds. */
    var found = Finding.FINE

    /** Whether the person comes back from the phone's pages with nothing changed. */
    var forgetful = false

    /** The computer that [setUp] links. */
    var arrives = peer("new", "Living room PC", "cable")

    /** The phone is plugged in, and a computer sets it up as it does over a real cable: the last things come on after the link. */
    suspend fun setUp(memory: Memory, after: Long = 4_000) {
        delay(after)
        plug.value = Plug.IN
        delay(after)
        access.value = phone(extended = false, autostart = true)
        alone.value = Alone(supported = true)
        computers.update { it + arrives }
        memory.setUpByCable()
        memory.welcome(arrives.id)
        delay(after)
        access.value = phone(autostart = true)
    }

    /** The first computer answers. */
    fun comes() {
        computers.update { all -> listOf(all.first().copy(online = true, route = "local")) + all.drop(1) }
        connecting.value = false
    }

    override fun unlink(computer: String) = computers.update { all -> all.filterNot { it.id == computer } }

    override suspend fun diagnose(computer: String): Finding {
        delay(1_200)
        return found
    }

    override fun hurry() = Unit
    override fun lookAgain() = Unit

    override fun returned(need: String) {
        if (need == Need.RESTRICTED_SETTINGS) {
            if (refusedOnce) done(need) else refusedOnce = true
        } else if (need == Need.AUTOSTART || !forgetful) {
            done(need)
        }
    }

    /** [need] is met: whatever waited for nothing else works now. */
    fun done(need: String) = access.update { all ->
        all.map { item ->
            if (need !in item.missing) return@map item
            val left = item.missing - need
            item.copy(state = if (left.isEmpty()) State.READY else State.OFF, missing = left)
        }
    }

    override fun allow(what: What, on: Boolean) = access.update { all ->
        all.map { item ->
            if (item.id != what) item else if (on) Item(what, State.READY) else Item(what, State.OFF, missing = listOf(Need.TURNED_OFF))
        }
    }

    override val clipboardKeptFrom = MutableStateFlow(emptySet<String>())
    override fun shareClipboard(computer: String, on: Boolean) = clipboardKeptFrom.update { if (on) it - computer else it + computer }
    override fun pages(need: String): List<Intent> = emptyList()
    override val offers = MutableStateFlow(listOf("a", "b", "new", "studio", "laptop").associateWith { Tool.entries.toSet() })
    override fun open(context: Context, tool: Tool, computer: String) = Unit
    override val uses = MutableStateFlow(emptyList<Use>())
    override fun stop(use: Use) {
        uses.update { it - use }
        if (use.what == What.MICROPHONE || use.what == What.CAMERA) stopped.update { it + Stop(use.peer, use.what) }
    }
    override val stopped = MutableStateFlow(emptySet<Stop>())
    override fun allowAgain(stop: Stop) = stopped.update { it - stop }
    override val sent = MutableStateFlow(emptyList<Sent>())
    override fun forgetSent() = sent.update { emptyList() }

    /** What is on its way now, for the sheet that says how far it is. */
    val lot = MutableStateFlow<Lot?>(null)
    private val scope = MainScope()
    private var sending: Job? = null

    /** What time it is here. */
    var now: () -> Long = System::currentTimeMillis

    /** Sends [files] as fast as a Wi-Fi does, by the names they have on this stage. */
    override fun send(context: Context, files: List<Uri>, computer: String) {
        val to = computers.value.firstOrNull { it.id == computer } ?: return
        sending = scope.launch {
            val all = Lot(to, files.size, Before.REACHING, total = files.size * FILE_BYTES)
            lot.value = all
            delay(REACHES_MS)
            files.forEachIndexed { index, file ->
                val name = file.lastPathSegment.orEmpty()
                sent.update { listOf(Sent(name, computer, now(), Sent.State.GOING)) + it }
                for (piece in 1..PIECES) {
                    lot.value = all.copy(before = null, name = name, saved = index, sent = FILE_BYTES * index + FILE_BYTES * piece / PIECES)
                    delay(PIECE_MS)
                }
                sent.update { listOf(it.first().copy(state = Sent.State.ARRIVED)) + it.drop(1) }
            }
            lot.value = all.copy(before = null, saved = files.size, sent = all.total, end = End.SENT)
        }
    }

    fun cancel() {
        sending?.cancel()
        sent.update { all -> all.filterNot { it.state == Sent.State.GOING } }
        lot.update { it?.copy(end = End.CANCELLED) }
    }
    override fun unsend(later: String, copy: String?) = sent.update { all -> all.filterNot { it.later == later && it.copy == copy } }
    override fun sendClipboard(computer: String) = if (computers.value.any { it.id == computer && it.online }) R.string.clip_sent else R.string.share_later
    override fun setUpAlone(context: Context) = alone.update { it.copy(waiting = true) }
    override fun startAlone() = alone.update { it.copy(running = true) }
    override fun keepLimit() = alone.update { it.copy(limitOff = false) }

    /** A computer sees the screen, and a few things were sent. */
    fun busy() {
        uses.value = listOf(Use(What.SCREEN, "a", SystemClock.elapsedRealtime() - 250_000))
        val hour = 3_600_000L
        val now = System.currentTimeMillis()
        sent.value = listOf(
            Sent("Beach.jpg", "a", now - hour / 3, Sent.State.ARRIVED),
            Sent("Tickets.pdf", "a", now - 3 * hour, Sent.State.ARRIVED),
            Sent(null, "a", now - 26 * hour, Sent.State.SENT),
            Sent("Long evening.mp4", "a", now - 27 * hour, Sent.State.CANCELLED),
            Sent("Everything from the summer in one very long file name.zip", "a", now - 50 * hour, Sent.State.FAILED),
        )
    }

    /** What the website and the film show: one computer, and what a person may have sent it by twenty to ten in the morning. */
    fun showcase() {
        val today = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, 9)
            set(Calendar.MINUTE, 41)
        }.timeInMillis
        val minute = 60_000L
        now = { today }
        computers.value = listOf(peer("studio", "Studio PC", "local"))
        arrives = peer("studio", "Studio PC", "cable")
        sent.value = listOf(
            Sent("Boarding pass.pdf", "studio", today - 3 * minute, Sent.State.ARRIVED),
            Sent(null, "studio", today - 29 * minute, Sent.State.SENT, link = true),
            Sent("Floor plan.pdf", "studio", today - 54 * minute, Sent.State.ARRIVED),
            Sent("Beach.jpg", "studio", today - 1_300 * minute, Sent.State.ARRIVED),
            Sent(null, "studio", today - 1_340 * minute, Sent.State.SENT),
        )
    }

    companion object {
        /** A photo, in pieces that come as often as the real ones are shown. */
        private const val FILE_BYTES = 4_200_000L
        private const val PIECES = 36
        private const val PIECE_MS = 16L
        private const val REACHES_MS = 120L

        fun peer(id: String, name: String, route: String?) = Peer(id, Device(name, "desktop"), 1_766_000_000, route != null, route)

        private val calls = listOf(
            Manifest.permission.READ_PHONE_STATE,
            Manifest.permission.READ_CALL_LOG,
            Manifest.permission.ANSWER_PHONE_CALLS,
            Manifest.permission.CALL_PHONE,
            Manifest.permission.READ_CONTACTS,
        ).map(Need::permission)
        private val photos = listOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO).map(Need::permission)

        /** What each thing takes on a phone where nothing is on yet. */
        private val all: Map<What, List<String>> = mapOf(
            What.NOTIFICATIONS to listOf(Need.NOTIFICATION_ACCESS),
            What.WHATSAPP to listOf(Need.NOTIFICATION_ACCESS),
            What.MESSAGES to listOf(Need.NOTIFICATION_ACCESS),
            What.CALLS to calls,
            What.CONTACTS to listOf(Need.permission(Manifest.permission.READ_CONTACTS)),
            What.TOUCH to listOf(Need.ACCESSIBILITY),
            What.TYPING to listOf(Need.ACCESSIBILITY),
            What.APPS to listOf(Need.ACCESSIBILITY),
            What.MICROPHONE to listOf(Need.permission(Manifest.permission.RECORD_AUDIO)),
            What.CAMERA to listOf(Need.permission(Manifest.permission.CAMERA)),
            What.PHOTOS to photos,
            What.FILES to listOf(Need.ALL_FILES),
            What.BACKGROUND to listOf(Need.BATTERY),
            What.RESTARTS to listOf(Need.NETWORK, Need.WIFI, Need.DEVELOPER),
        )

        /** A phone that lacks [missing] and has everything else. */
        fun phone(missing: Set<String> = emptySet(), extended: Boolean = true, autostart: Boolean = false, restricted: Boolean = false, full: Boolean = true) =
            What.entries.map { what ->
                val needs = all[what].orEmpty().filter { it in missing } +
                    listOfNotNull(Need.AUTOSTART.takeIf { autostart && (what == What.BACKGROUND || what == What.RESTARTS) })
                val kept = Need.ACCESSIBILITY in needs || Need.NOTIFICATION_ACCESS in needs
                when {
                    kept && !full -> Item(what, State.OFF, missing = listOf(Need.FULL_APP))
                    kept && restricted -> Item(what, State.OFF, missing = listOf(Need.RESTRICTED_SETTINGS) + needs)
                    needs.isNotEmpty() -> Item(what, State.OFF, missing = needs, unsure = needs.first() == Need.AUTOSTART)
                    !extended && what in setOf(What.APP_WINDOWS, What.HANDOFF) -> Item(what, State.OFF, missing = listOf(Need.EXTENDED))
                    !extended && what == What.MESSAGES -> Item(what, State.READY, limits = listOf("new-only"))
                    !extended && what == What.SCREEN -> Item(what, State.ASKS, limits = listOf("asks-each-time", "stops-at-lock"))
                    !extended && what == What.CLIPBOARD -> Item(what, State.READY, limits = listOf("by-tap"))
                    !extended && what == What.APPS -> Item(what, State.READY, limits = listOf("phone-screen"))
                    else -> Item(what, State.READY)
                }
            }

        /** The Wi-Fi is another matter: it only comes up once the helper runs. */
        val everything: Set<String> = all.values.flatten().toSet() - setOf(Need.NETWORK, Need.WIFI, Need.DEVELOPER)
    }
}
