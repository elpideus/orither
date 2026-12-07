package dev.orither.feature.helper

import android.content.Context
import android.os.SystemClock
import android.provider.Settings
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

/** Only a computer starts an engine, and it asks for the status afterwards, which wakes this. This is in case it did not. */
private const val LOOK_AGAIN_MS = 5 * 60_000L

/** A watch that failed, as when something else holds the engine's port, is tried again after this. */
private const val RETRY_MS = 10_000L

/** How long the person is told why the engine stopped, from computers that connect later. */
private const val TOLD_FOR_MS = 24 * 60 * 60_000L

/** The engine's death, and why. [after] is how the next engine found debugging, once one runs. */
internal data class Stopped(val why: Why, val at: Long, val before: Debugging, val after: Debugging? = null)

/**
 * Keeps a connection to the engine, which ends the moment it dies. Then it says why, as far as
 * the phone can tell, so that the computer starts it again and the person learns what happened.
 * Nothing runs while the engine lives: the connection just waits.
 */
internal class Watch(
    context: Context,
    private val engine: EngineClient,
    private val scope: CoroutineScope,
    private val lost: (Stopped) -> Unit,
) {
    private val resolver = context.contentResolver
    private val memory = context.getSharedPreferences("watch", Context.MODE_PRIVATE)
    private val kicks = Channel<Unit>(Channel.CONFLATED)
    private val latest = MutableStateFlow<Stopped?>(null)

    /** The last death, while it is still worth telling about. */
    val stopped: StateFlow<Stopped?> = latest

    /** How debugging stood as the engine being watched started. On disk, for a death while the app was not running. */
    private var watched: Debugging?
        get() = memory.getString(WATCHED, null)?.let { runCatching { Debugging.fromJson(JSONObject(it)) }.getOrNull() }
        set(value) = memory.edit { if (value == null) remove(WATCHED) else putString(WATCHED, value.toJson().toString()) }

    fun start() = scope.launch {
        while (true) {
            when (engine.version()) {
                Protocol.VERSION -> {
                    val watching = runCatching { engine.watch(::started) }
                    if (watching.isSuccess) died() else delay(RETRY_MS)
                }
                // None: it may have died while the app was not running.
                null -> {
                    died()
                    rest()
                }
                // One from an older install: a computer replaces it, and asks for the status after.
                else -> rest()
            }
        }
    }

    /** Looks at once, as when a computer may just have started the engine. */
    fun kick() {
        kicks.trySend(Unit)
    }

    /** The newest death, with its answer made better by how the running engine found debugging. */
    fun explained(now: Debugging?): Stopped? {
        val stopped = latest.value ?: return null
        if (System.currentTimeMillis() - stopped.at > TOLD_FOR_MS) return null
        if (stopped.after != null || now == null) return stopped
        return stopped.copy(why = Why.after(stopped.why, stopped.before, now), after = now).also { latest.value = it }
    }

    private suspend fun rest() {
        withTimeoutOrNull(LOOK_AGAIN_MS) { kicks.receive() }
    }

    private fun started(now: Debugging) {
        watched = now
        explained(now)
    }

    private suspend fun died() {
        val before = watched ?: return
        // The switches as the engine died. Android may undo the person's change within a second, as
        // it turns USB debugging back on for a phone without USB hardware, so they are read again after.
        val usbThen = global(Settings.Global.ADB_ENABLED)
        val developerThen = global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED)
        delay(SETTLE_MS)
        // A computer replacing the engine, rather than its death: the loop watches the new one.
        if (engine.isRunning()) return
        watched = null
        // The phone started again since: that is the usual way back, not a death.
        if (!Why.sameBoot(before, before.copy(boot = System.currentTimeMillis() - SystemClock.elapsedRealtime()))) return
        val usb = usbThen.takeIf { it == "0" } ?: global(Settings.Global.ADB_ENABLED)
        val developer = developerThen.takeIf { it == "0" } ?: global(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED)
        val why = Why.at(before, usb, developer)
        Log.i(TAG, "the engine stopped: ${why.id} (USB debugging $usbThen then $usb, Developer options $developerThen then $developer)")
        val stopped = Stopped(why, System.currentTimeMillis(), before)
        latest.value = stopped
        lost(stopped)
    }

    private fun global(name: String) = runCatching { Settings.Global.getString(resolver, name) }.getOrNull().orEmpty()
}
