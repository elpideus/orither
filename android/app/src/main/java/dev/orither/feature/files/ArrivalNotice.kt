package dev.orither.feature.files

import android.app.Activity
import android.app.DownloadManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.annotation.StringRes
import androidx.core.content.FileProvider
import dev.orither.R
import dev.orither.feature.Features
import dev.orither.feature.cancelApart
import dev.orither.feature.notifyApart
import dev.orither.link.Link
import java.io.File

private const val CHANNEL = "arriving"
private const val COMING = 20
private const val OVER = 21

/** The names a notice has room for. */
private const val NAMES = 6

/** The letters of one that it has room for. */
private const val LONG_NAME = 60
private const val AUTHORITY = "dev.orither.files"
private const val STORAGE = "com.android.externalstorage.documents"
private const val EXTRA_FOLDER = "folder"

/** Says on the phone what a computer sends: how far it is, with a way to cancel it, and then where it is or why it is not. No sound. */
internal class ArrivalNotice(private val context: Context) : ArrivalSigns {
    private val notifications = context.getSystemService(NotificationManager::class.java)

    init {
        // Those of an app that was ended have nobody else to take them away.
        notifications.activeNotifications.filter { it.id == COMING }.forEach { cancelled(it.tag) }
    }

    override fun coming(key: String, lot: Lot) {
        val stop = Intent(context, CancelArrival::class.java).setIdentifier(key)
        show(key, COMING) {
            setContentTitle(context.resources.getQuantityString(R.plurals.arrival_coming, lot.count, lot.count, name(lot)))
            setContentText(short(lot.name))
            setOngoing(true)
            setProgress(100, (lot.part * 100).toInt(), false)
            addAction(Notification.Action.Builder(null, context.getString(R.string.cancel), PendingIntent.getBroadcast(context, 0, stop, PendingIntent.FLAG_IMMUTABLE)).build())
        }
    }

    override fun cancelled(key: String) = notifications.cancelApart(COMING, key)

    override fun over(key: String, lot: Lot) {
        cancelled(key)
        // The person's own cancel needs no word, unless something had come before.
        if (lot.saved.isEmpty() && lot.problem?.second == Why.CANCELLED) return
        // What was copied before is not what the clipboard holds now.
        show(if (lot.copied) lot.peer else "$key ${lot.since}", OVER) {
            val text = lot.problem?.let { (file, why) -> why(file, why, lot) } ?: names(lot.saved)
            setContentTitle(title(lot))
            setContentText(text)
            setStyle(Notification.BigTextStyle().bigText(text))
            setAutoCancel(true)
            lot.saved.firstOrNull()?.let { setContentIntent(OpenArrived.intent(context, it, folder = lot.saved.size > 1)) }
        }
    }

    private fun show(tag: String, id: Int, content: Notification.Builder.() -> Unit) {
        val channel = NotificationChannel(CHANNEL, context.getString(R.string.arrival_channel), NotificationManager.IMPORTANCE_LOW)
        channel.setShowBadge(false)
        notifications.createNotificationChannel(channel)
        val notice = Notification.Builder(context, CHANNEL).setSmallIcon(R.drawable.ic_notification).setOnlyAlertOnce(true).apply(content)
        runCatching { notifications.notifyApart(id, notice, tag) }
    }

    private fun title(lot: Lot): String {
        val saved = lot.saved.size
        return when {
            saved == 0 -> context.resources.getQuantityString(R.plurals.arrival_lost, lot.count, lot.count, name(lot))
            saved < lot.count -> context.getString(R.string.arrival_some, saved, lot.count, name(lot))
            else -> context.resources.getQuantityString(R.plurals.arrival_here, saved, saved, name(lot))
        }
    }

    private fun names(files: List<File>): String {
        val names = files.take(NAMES).joinToString("\n") { short(it.name) }
        return if (files.size > NAMES) "$names\n${context.getString(R.string.arrival_more, files.size - NAMES)}" else names
    }

    /** [name] as far as it helps to know the file by, with its end, which says what it is. */
    private fun short(name: String) = if (name.length <= LONG_NAME) name else "${name.take(LONG_NAME - 12)}…${name.takeLast(11)}"

    private fun why(file: String, why: Why, lot: Lot): String =
        if (why == Why.CANCELLED) context.getString(R.string.arrival_you) else "${context.getString(words(why), name(lot))}\n${short(file)}"

    @StringRes
    private fun words(why: Why) = when (why) {
        Why.NAME_TOO_LONG -> R.string.arrival_name_too_long
        Why.NO_ROOM -> R.string.arrival_no_room
        Why.NO_FOLDER -> R.string.arrival_no_folder
        Why.CUT -> R.string.arrival_cut
        Why.BROKE_OFF -> R.string.arrival_broke_off
        Why.NO_NAME, Why.NOT_THERE, Why.CANCELLED, Why.FAILED -> R.string.arrival_failed
    }

    private fun name(lot: Lot) = Link.peers.value.find { it.id == lot.peer }?.device?.name ?: context.getString(R.string.arrival_computer)
}

/** "Cancel" on a notice of files that come. */
class CancelArrival : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        intent.identifier?.let(Features.arrivals::cancel)
    }
}

/**
 * Opens a file that came from a computer, or its folder: for several, for an app to install, which a
 * tap on a notice is not to begin, and where no app takes the file. Shows nothing itself.
 */
class OpenArrived : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val file = intent.identifier?.let(::File)
        if (file != null) {
            val ways = listOfNotNull(view(file).takeUnless { intent.getBooleanExtra(EXTRA_FOLDER, false) }, folder(file.parentFile), Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
            if (ways.none { runCatching { startActivity(it) }.isSuccess }) Toast.makeText(this, file.path, Toast.LENGTH_LONG).show()
        }
        finish()
    }

    private fun view(file: File): Intent? {
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: return null
        if (type in NOT_TO_VIEW || !file.exists()) return null
        // A card's files have no address of this kind.
        val uri = runCatching { FileProvider.getUriForFile(this, AUTHORITY, file) }.getOrNull() ?: return null
        return Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }

    private fun folder(folder: File?): Intent? {
        val own = Environment.getExternalStorageDirectory()
        val document = when {
            folder == null -> return null
            folder.startsWith(own) -> "primary:${folder.relativeTo(own).path}"
            // "/storage/1234-ABCD/Music"
            else -> folder.path.removePrefix("/storage/").let { "${it.substringBefore('/')}:${it.substringAfter('/', "")}" }
        }
        return Intent(Intent.ACTION_VIEW).setDataAndType(DocumentsContract.buildDocumentUri(STORAGE, document), DocumentsContract.Document.MIME_TYPE_DIR)
    }

    companion object {
        /** An app to install, and what no app knows: Google Play services takes that all the same, and closes at once. */
        private val NOT_TO_VIEW = setOf("application/vnd.android.package-archive", "application/octet-stream")

        /** Opens [file], or its [folder]. */
        fun intent(context: Context, file: File, folder: Boolean): PendingIntent {
            val open = Intent(context, OpenArrived::class.java).setIdentifier(file.path).putExtra(EXTRA_FOLDER, folder).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            return PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
    }
}
