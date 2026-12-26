package dev.orither.link

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dev.orither.feature.setup.Staying
import dev.orither.feature.update.AfterUpdate

/** Brings the link back after the phone restarts or the app updates, and then the app's window if that was open. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // Android may refuse even here, for one if the phone was so busy that this comes late.
        Staying.up(context)
        if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) AfterUpdate(context).bringBack()
    }
}
