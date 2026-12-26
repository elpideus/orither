package dev.orither.feature.update

import android.app.Activity
import android.app.ActivityManager
import android.app.Application
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.feature.control.ControlService

/**
 * What is left to do once an update ended this app and Android started the new one: a window that
 * was open comes back where Android lets an app do that, which is with its accessibility service
 * on. Otherwise a quiet notice says why it went. With no window open nothing is said, as the
 * computer does.
 */
internal class AfterUpdate(private val context: Context) {
    fun bringBack() {
        val ended = lastEnd() ?: return
        if (!ended.wasOpen) return
        // Android turns the accessibility service on again a moment after the app has started.
        val main = Handler(Looper.getMainLooper())
        val until = System.currentTimeMillis() + SERVICE_WITHIN_MS
        fun look() {
            val service = ControlService.running.value
            when {
                !mayReturn(System.currentTimeMillis() - ended.at, unlocked()) -> tell()
                service != null -> service.startActivity(window())
                System.currentTimeMillis() < until -> main.postDelayed(::look, LOOK_EVERY_MS)
                else -> tell()
            }
        }
        look()
    }

    private class End(val wasOpen: Boolean, val at: Long)

    /** How this app's process ended last. Android says so from 11 on. */
    private fun lastEnd(): End? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val ends = context.getSystemService(ActivityManager::class.java).getHistoricalProcessExitReasons(context.packageName, 0, SEVERAL)
        val last = ends.filter { it.processName == context.packageName }.maxByOrNull { it.timestamp } ?: return null
        return End(wasOpen(last.processStateSummary), last.timestamp)
    }

    private fun unlocked() = context.getSystemService(PowerManager::class.java).isInteractive &&
        !context.getSystemService(KeyguardManager::class.java).isKeyguardLocked

    private fun window() = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    private fun tell() {
        val notifications = context.getSystemService(NotificationManager::class.java)
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.helper_channel), NotificationManager.IMPORTANCE_LOW),
        )
        val notice = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.updated_title))
            .setContentText(context.getString(R.string.updated_about))
            .setContentIntent(PendingIntent.getActivity(context, 0, window(), PendingIntent.FLAG_IMMUTABLE))
            .setAutoCancel(true)
            .build()
        runCatching { notifications.notify(NOTIFICATION, notice) }
    }

    /** Notes whether a window of this app is open, for the version after this one. */
    private class Windows(private val manager: ActivityManager) : Application.ActivityLifecycleCallbacks {
        private var open = 0

        init {
            note()
        }

        override fun onActivityStarted(activity: Activity) = note(1)

        override fun onActivityStopped(activity: Activity) = note(-1)

        private fun note(more: Int = 0) {
            open += more
            runCatching { manager.setProcessStateSummary(byteArrayOf(if (open > 0) OPEN else CLOSED)) }
        }

        override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit

        override fun onActivityResumed(activity: Activity) = Unit

        override fun onActivityPaused(activity: Activity) = Unit

        override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit

        override fun onActivityDestroyed(activity: Activity) = Unit
    }

    companion object {
        private const val CHANNEL = "helper"
        private const val NOTIFICATION = 19
        private const val SEVERAL = 5
        private const val LOOK_EVERY_MS = 200L
        private const val SERVICE_WITHIN_MS = 5_000L

        /** After this long the person is likely at something else, which no window may cover. */
        private const val AT_IT_FOR_MS = 10_000L
        private const val OPEN: Byte = 1
        private const val CLOSED: Byte = 0

        fun watch(app: Application) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
            app.registerActivityLifecycleCallbacks(Windows(app.getSystemService(ActivityManager::class.java)))
        }

        internal fun wasOpen(noted: ByteArray?): Boolean = noted?.firstOrNull() == OPEN

        /** Whether the person is still where the window was. */
        internal fun mayReturn(sinceMs: Long, unlocked: Boolean): Boolean = unlocked && sinceMs in 0..AT_IT_FOR_MS
    }
}
