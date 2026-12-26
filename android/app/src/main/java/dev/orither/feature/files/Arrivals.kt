package dev.orither.feature.files

import android.os.SystemClock
import dev.orither.feature.flag
import dev.orither.feature.text
import dev.orither.feature.textOrNull
import dev.orither.link.Link
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement

/** A computer that does not say how many files it sends has the next one here this soon after the last. */
private const val NEXT_WITHIN_MS = 1_500L

/** Android drops a notice's updates when they come faster than a few a second. */
private const val SHOWN_EVERY_MS = 500L

/** What is over sooner needs no notice while it comes. */
private const val SHOWN_AFTER_MS = 700L

/** One file as small as this has none however slow it is. */
private const val SMALL = 64 * 1024L

/** Files that a computer sends together, and how far they are. */
internal data class Lot(
    val peer: String,
    /** How many there are, as the computer said, or else how many have come so far. */
    val count: Int,
    val since: Long,
    val saved: List<File> = emptyList(),
    val lost: Int = 0,
    /** The file that comes now, or came last. */
    val name: String = "",
    val got: Long = 0,
    /** How long that file is. */
    val size: Long = 0,
    /** The first that was not saved, and why not. */
    val problem: Pair<String, Why>? = null,
    val cancelled: Boolean = false,
    /** What was copied on the computer: only the last such lot is worth a word, as with a clipboard. */
    val copied: Boolean = false,
) {
    val ended: Int get() = saved.size + lost

    /** How much of it is here, from 0 to 1. */
    val part: Float get() = ((ended + if (size == 0L) 0f else got.toFloat() / size) / count).coerceIn(0f, 1f)

    /** Whether it is worth a notice while it still comes. */
    fun shows(now: Long) = !cancelled && now - since >= SHOWN_AFTER_MS && (count > 1 || size > SMALL)
}

/** Where the person sees lots of files, each by its key. */
internal interface ArrivalSigns {
    /** It still comes. */
    fun coming(key: String, lot: Lot)

    /** The person cancelled it: it goes at once, whatever its computer still sends. */
    fun cancelled(key: String)

    /** It is over, and nothing more is said of it on its way. */
    fun over(key: String, lot: Lot)
}

/** One file of a lot, for whoever saves it. */
internal interface Arrival {
    /** [stop] ends the wait for the computer, once the person cancels. It runs at once if they did already. */
    fun onCancel(stop: () -> Unit)

    /** [bytes] more are here. Throws when the person has cancelled. */
    fun got(bytes: Int)
    fun saved(file: File)
    fun failed(why: Why)
}

/**
 * The files that computers send to this phone, while they come and once they are there. A computer
 * may give those it sends together a `batch` and say their `count`. Those of one that does not are
 * a lot while each comes right after the last.
 */
internal class Arrivals(
    private val signs: ArrivalSigns,
    private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
    private val clock: () -> Long = SystemClock::elapsedRealtime,
    private val online: (String) -> Boolean = { peer -> Link.peers.value.any { it.id == peer && it.online } },
) {
    private class Going(var lot: Lot, val counted: Boolean) {
        val stops = mutableListOf<() -> Unit>()

        /** How many of its files come at this moment. */
        var open = 0
        var ending: Job? = null
        var shown: Lot? = null
    }

    private val lots = HashMap<String, Going>()
    private var showing: Job? = null

    /** A file comes from [peer], with [body] as `files/write` or `clipboard/put` has it. */
    @Synchronized
    fun begin(peer: String, body: JsonElement): Arrival {
        val batch = body.textOrNull("batch")
        val key = "$peer ${batch.orEmpty()}"
        val count = body.textOrNull("count")?.toIntOrNull()?.takeIf { it > 0 }
        val going = lots.getOrPut(key) { Going(Lot(peer, count ?: 0, clock(), copied = body.textOrNull("last") != null), counted = count != null) }
        going.ending?.cancel()
        going.open++
        going.lot = going.lot.run {
            copy(count = if (going.counted) this.count else maxOf(this.count, ended + going.open), name = File(body.text("name")).name, got = 0, size = body.text("size").toLong())
        }
        if (showing == null) showing = scope.launch { do delay(SHOWN_EVERY_MS) while (show()) }
        return One(key, going, going.lot.name, last = body.flag("last"))
    }

    /** The person wants no more of the lot with this [key]. */
    fun cancel(key: String) {
        val stops = synchronized(this) {
            val going = lots[key] ?: return
            going.lot = going.lot.copy(cancelled = true)
            signs.cancelled(key)
            going.stops.toList()
        }
        stops.forEach { it() }
    }

    /** Shows each lot that is worth it. False once there is none. */
    @Synchronized
    private fun show(): Boolean {
        for ((key, going) in lots) {
            if (going.lot == going.shown || !going.lot.shows(clock())) continue
            going.shown = going.lot
            signs.coming(key, going.lot)
        }
        // Here, where no file can begin: the next one starts it again.
        if (lots.isEmpty()) showing = null
        return lots.isNotEmpty()
    }

    private inner class One(private val key: String, private val going: Going, private val name: String, private val last: Boolean) : Arrival {
        private var stop: (() -> Unit)? = null

        override fun onCancel(stop: () -> Unit) {
            val now = synchronized(this@Arrivals) {
                this.stop = stop
                going.stops += stop
                going.lot.cancelled
            }
            if (now) stop()
        }

        override fun got(bytes: Int) = synchronized(this@Arrivals) {
            if (going.lot.cancelled) throw Unsaved(Why.CANCELLED)
            going.lot = going.lot.run { copy(got = got + bytes) }
        }

        override fun saved(file: File) = end { copy(saved = saved + file) }

        override fun failed(why: Why) = end { copy(lost = lost + 1, problem = problem ?: (name to why)) }

        private fun end(how: Lot.() -> Lot) = synchronized(this@Arrivals) {
            going.stops -= setOfNotNull(stop)
            going.open--
            going.lot = going.lot.how().copy(got = 0)
            if (going.open > 0) return@synchronized
            // How the connection does shows only a moment after it cut a file.
            val whole = last || going.counted && going.lot.ended >= going.lot.count
            going.ending = scope.launch {
                if (!whole || going.lot.problem?.second == Why.CUT) delay(NEXT_WITHIN_MS)
                over(key, going)
            }
        }
    }

    @Synchronized
    private fun over(key: String, going: Going) {
        if (going.open > 0 || lots[key] !== going) return
        lots -= key
        val lot = going.lot
        signs.over(key, if (lot.problem?.second == Why.CUT && !online(lot.peer)) lot.copy(problem = lot.problem.first to Why.BROKE_OFF) else lot)
    }
}
