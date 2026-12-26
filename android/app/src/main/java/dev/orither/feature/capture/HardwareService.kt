package dev.orither.feature.capture

import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.ServiceCompat
import dev.orither.feature.access.What
import dev.orither.feature.cancelApart
import dev.orither.feature.hardware.HardwareNotice
import dev.orither.feature.notifyApart
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull

private const val NOTIFICATION = 14
private const val START_WITHIN_MS = 5_000L

/**
 * Holds the microphone and the camera while the app lends them itself, with [HardwareNotice].
 * Android gives them to an app in the background only while such a service runs, and since Android
 * 11 lets one start only from the screen or while the accessibility service is on.
 */
class HardwareService : Service() {
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val used = using
        // A start that was called off meanwhile.
        if (used.isEmpty()) stopSelf(startId) else answer?.complete(runCatching {
            getSystemService(NotificationManager::class.java).notifyApart(NOTIFICATION, HardwareNotice.inUse(this, used)) {
                ServiceCompat.startForeground(this, NOTIFICATION, it, types(used.values.flatten().toSet()))
            }
        })
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        getSystemService(NotificationManager::class.java).cancelApart(NOTIFICATION)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun types(used: Set<What>): Int = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) 0 else
        (if (What.MICROPHONE in used) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0) or
            (if (What.CAMERA in used) ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA else 0)

    companion object {
        private val lock = Mutex()

        /** By the computer that uses it. */
        @Volatile private var using: Map<String, Set<What>> = emptyMap()

        @Volatile private var answer: CompletableDeferred<Result<Unit>>? = null

        /**
         * Holds what of the microphone and the camera [used] says, by computer, and lets go of the rest.
         * False if Android refuses: what it held until then goes on, with the notice it has.
         */
        internal suspend fun hold(context: Context, used: () -> Map<String, Set<What>>): Boolean = lock.withLock {
            val (before, now) = using to used()
            if (now == before) return true
            using = now
            val service = Intent(context, HardwareService::class.java)
            if (now.isEmpty()) {
                context.stopService(service)
                return true
            }
            val started = CompletableDeferred<Result<Unit>>().also { answer = it }
            // Not startForegroundService: the link's own service lets this start, and a refusal then ends in no crash.
            val refusal = runCatching { context.startService(service) }.exceptionOrNull()
                ?: withTimeoutOrNull(START_WITHIN_MS) { started.await() }.let { if (it == null) IllegalStateException("no answer") else it.exceptionOrNull() }
            if (refusal == null) return true
            Log.w("Orither", "holding $now: $refusal")
            using = before
            if (before.isEmpty()) context.stopService(service)
            false
        }
    }
}
