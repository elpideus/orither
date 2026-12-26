package dev.orither.feature.clipboard

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.Toast
import androidx.activity.ComponentActivity
import dev.orither.R
import dev.orither.feature.screen.HandoffTile
import dev.orither.feature.share.Sharing

/**
 * Sends what was copied on the phone to the computer in use, by a tap in Quick Settings or on the
 * link's notice. Android lets only the app on the screen read the clipboard, so this has a window
 * for that moment, with nothing in it.
 */
class SendClipboardActivity : ComponentActivity() {
    private var sent = false

    override fun onWindowFocusChanged(focused: Boolean) {
        super.onWindowFocusChanged(focused)
        // Before it has the focus, Android says that nothing was copied.
        if (!focused || sent) return
        sent = true
        Toast.makeText(applicationContext, send(), Toast.LENGTH_LONG).show()
        finish()
    }

    private fun send(): String {
        val computer = HandoffTile.target(this) ?: return getString(R.string.handoff_offline)
        val copy = copied(this) ?: return getString(R.string.clip_nothing)
        return getString(Sharing.of(this).sendCopied(copy, computer.id), computer.device.name)
    }

    companion object {
        fun intent(context: Context): Intent =
            Intent(context, SendClipboardActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

        fun pending(context: Context): PendingIntent =
            PendingIntent.getActivity(context, 0, intent(context), PendingIntent.FLAG_IMMUTABLE)
    }
}

/** Text that was copied on this phone, and whether it is a password or the like. */
internal class Copied(val text: String, val sensitive: Boolean)

/** Whether the app this was copied in, such as a password manager, asks not to show it. */
internal val ClipData.isSensitive: Boolean
    @SuppressLint("InlinedApi") // Apps may set it before Android 13 too, which only named it.
    get() = description.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true

/** The text that was copied on this phone, or null when it was something else. Only the app with the focus gets it. */
internal fun copied(context: Context): Copied? {
    val clip = context.getSystemService(ClipboardManager::class.java).primaryClip ?: return null
    val isText = clip.description.hasMimeType("text/*") && !clip.description.hasMimeType(ClipDescription.MIMETYPE_TEXT_URILIST)
    val text = clip.takeIf { isText && it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
    return text?.takeIf(String::isNotEmpty)?.let { Copied(it, clip.isSensitive) }
}

/** A Quick Settings button for [SendClipboardActivity]. */
class ClipboardTile : TileService() {
    override fun onStartListening() {
        val tile = qsTile ?: return
        val computer = HandoffTile.target(this)
        tile.state = if (computer == null) Tile.STATE_UNAVAILABLE else Tile.STATE_INACTIVE
        tile.label = getString(R.string.clip_send)
        tile.subtitle = computer?.device?.name ?: getString(R.string.handoff_offline_short)
        tile.updateTile()
    }

    override fun onClick() {
        if (isLocked) unlockAndRun(::open) else open()
    }

    private fun open() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(SendClipboardActivity.pending(this))
        } else {
            @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
            startActivityAndCollapse(SendClipboardActivity.intent(this))
        }
    }
}
