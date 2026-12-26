package dev.orither.feature.capture

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.projection.MediaProjectionManager
import android.os.IBinder
import android.util.Log
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.feature.cancelApart
import dev.orither.feature.notifyApart

private const val CHANNEL = "capture"
private const val NOTIFICATION = 17
private const val EXTRA_RESULT = "result"
private const val EXTRA_DATA = "data"
private const val ACTION_STOP = "dev.orither.capture.STOP"

/**
 * Says on the phone that a computer has its screen, as Android requires while it does, with a way
 * to end it there.
 */
class CaptureService : Service() {
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            Projections.release()
            return START_NOT_STICKY
        }
        val data = intent?.let { IntentCompat.getParcelableExtra(it, EXTRA_DATA, Intent::class.java) }
        try {
            getSystemService(NotificationManager::class.java).notifyApart(NOTIFICATION, notification()) {
                ServiceCompat.startForeground(this, NOTIFICATION, it, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
            }
            val manager = getSystemService(MediaProjectionManager::class.java)
            val projection = data?.let { manager.getMediaProjection(intent.getIntExtra(EXTRA_RESULT, 0), it) }
            Projections.allowed(applicationContext, checkNotNull(projection) { "Android gave no screen" })
        } catch (failure: Exception) {
            Log.w("Orither", "taking the screen: $failure")
            Projections.refused()
            stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        getSystemService(NotificationManager::class.java).cancelApart(NOTIFICATION)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun notification(): Notification.Builder {
        val channel = NotificationChannel(CHANNEL, getString(R.string.capture_channel), NotificationManager.IMPORTANCE_LOW)
        channel.setShowBadge(false)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(
            this, 0, Intent(this, CaptureService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.capture_screen))
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.capture_stop), stop).build())
    }

    companion object {
        /** Takes the screen with the person's answer. Android wants the service there before the screen is taken. */
        fun project(context: Context, result: Int, data: Intent) = ContextCompat.startForegroundService(
            context,
            Intent(context, CaptureService::class.java).putExtra(EXTRA_RESULT, result).putExtra(EXTRA_DATA, data),
        )

        fun stop(context: Context) = context.stopService(Intent(context, CaptureService::class.java))
    }
}
