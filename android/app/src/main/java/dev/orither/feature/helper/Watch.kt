package dev.orither.feature.helper

import android.content.Context
import android.os.SystemClock
import android.util.Log
import androidx.core.content.edit
import dev.orither.engine.Debugging
import dev.orither.engine.EngineClient
import dev.orither.engine.Protocol
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

private const val TAG = "Orither"
private const val WATCHED = "watched"

/** Settings and a computer's restart move fast: what is left after this is the death's doing. */
private const val SETTLE_MS = 2_000L

/** A computer that starts an engine asks for the status afterwards, which wakes this. This is in case it did not. */
private const val LOOK_AGAIN_MS = 5 * 60_000L

/** The phone's own adb tries again this soon after a failure that may pass, as Wi-Fi not joined yet, then twice as long each time. */
private const val SOON_MS = 15_000L

/** A watch that failed, as when something else holds the engine's port, is tried again after this. */
private const val RETRY_MS = 10_000L

/** How long the person is told why the engine stopped, from computers that connect later. */
private const val TOLD_FOR_MS = 24 * 60 * 60_000L

/** The engine's death, and why. [after] is how the next engine found debugging, once one runs. */
internal data class Stopped(val why: Why, val at: Long, val before: Debugging, val after: Debugging? = null)

/**
 * Keeps a connection to the engine, which ends the moment it dies. Then it says why, as far as
 * the phone can tell, starts it again with the phone's own adb where it can ([restart], see
 * [OwnAdb]), and otherwise tells the computers ([lost]) so that one starts it. The person learns
 * what happened either way. Nothing runs while the engine lives: the connection just waits.
 * With no engine at all, as after the phone restarts, the phone's own adb starts one too.
 */
internal class Watch(
    context: Context,
    private val engine: EngineClient,
    private val scope: CoroutineScope,
    private val restart: suspend () -> Started,
    private val lost: (Stopped) -> Unit,
) {
    private val debugging = DebuggingSwitches(context)
    private val memory = context.getSharedPreferences("watch", Context.MODE_PRIVATE)
    private val kicks = Channel<Unit>(Channel.CONFLATED)
    private val latest = MutableStateFlow<Stopped?>(null)
    private val alive = MutableStateFlow(false)

    /** Whether the engine runs. Its death shows at once, and its start as soon as anything looks ([check], [kick]). */
    val running: StateFlow<Boolean> = alive

    /** The last death, while it is still worth telling about. */
    val stopped: StateFlow<Stopped?> = latest

    /** How debugging stood as the engine being watched started. On disk, for a death while the app was not running. */
    private var watched: Debugging?
        get() = memory.getString(WATCHED, null)?.let { runCatching { Debugging.fromJson(JSONObject(it)) }.getOrNull() }
        set(value) = memory.edit { if (value == null) remove(WATCHED) else putString(WATCHED, value.toJson().toString()) }

    fun start() = scope.launch {
        var soon = SOON_MS
        while (true) {
            val next = when (engine.version()) {
                Protocol.VERSION -> {
                    soon = SOON_MS
                    // Kicks until now were about this engine: one left over would cut a later wait short.
                    kicks.tryReceive()
                    val watching = runCatching { engine.watch(::started) }
                    alive.value = false
                    if (watching.isSuccess) {
                        died()
                    } else {
                        delay(RETRY_MS)
                        null
                    }
                }
                // None: it may have died while the app was not running, or the phone has just started.
                null -> died() ?: restart()
                // One from an older install: a computer replaces it, and asks for the status after.
                else -> Started.NO
            }
            when (next) {
                null, Started.YES -> Unit
                Started.NOT_YET -> {
                    rest(soon)
                    soon = (soon * 2).coerceAtMost(LOOK_AGAIN_MS)
                }
                Started.NO -> rest()
            }
        }
    }

    /** Looks at once, as when a computer may just have started the engine. */
    fun kick() {
        kicks.trySend(Unit)
    }

    /** Looks whether the engine runs, for whoever is about to read [running]. */
    suspend fun check() {
        if (alive.value || !engine.isRunning()) return
        alive.value = true
        // The loop is resting, and finds the engine now.
        kick()
    }

    /** The newest death, with its answer made better by how the running engine found debugging. */
    fun explained(now: Debugging?): Stopped? {
        val stopped = latest.value ?: return null
        if (System.currentTimeMillis() - stopped.at > TOLD_FOR_MS) return null
        if (stopped.after != null || now == null) return stopped
        return stopped.copy(why = Why.after(stopped.why, stopped.before, now), after = now).also { latest.value = it }
    }

    private suspend fun rest(ms: Long = LOOK_AGAIN_MS) {
        withTimeoutOrNull(ms) { kicks.receive() }
    }

    private fun started(now: Debugging) {
        Log.i(TAG, "the helper runs")
        alive.value = true
        watched = now
        explained(now)
    }

    /**
     * Says why the engine died, and has it started again: by the phone itself if it can, else by
     * the computers. Null when there was no death to tell of, as when the phone started since.
     */
    private suspend fun died(): Started? {
        val before = watched ?: return null
        // The switches as the engine died. Android may undo the person's change within a second, as
        // it turns USB debugging back on for a phone without USB hardware, so they are read again after.
        val usbThen = debugging.usb()
        val developerThen = debugging.developer()
        delay(SETTLE_MS)
        // A computer replacing the engine, rather than its death: the loop watches the new one.
        if (engine.isRunning()) return Started.YES
        watched = null
        // The phone started again since: that is the usual way back, not a death.
        if (!Why.sameBoot(before, before.copy(boot = System.currentTimeMillis() - SystemClock.elapsedRealtime()))) return null
        val usb = usbThen.takeIf { it == "0" } ?: debugging.usb()
        val developer = developerThen.takeIf { it == "0" } ?: debugging.developer()
        val why = Why.at(before, usb, developer)
        Log.i(TAG, "the engine stopped: ${why.id} (USB debugging $usbThen then $usb, Developer options $developerThen then $developer)")
        val stopped = Stopped(why, System.currentTimeMillis(), before)
        latest.value = stopped
        // The computers need not hear of a death the phone mended itself: its status still says why.
        val again = restart()
        if (again != Started.YES) lost(stopped)
        return again
    }
}
