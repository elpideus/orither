package dev.orither.feature

import android.app.Notification
import android.app.NotificationManager

/** What is added to a notice's id for its summary. */
private const val SUMMARY = 1000

/**
 * Shows [notice] by itself, whatever else of Orither's is there. For each notice whose tap, or a button on
 * it, does more than open Orither: Android puts an app's notices into one, also only two of them, where a tap on
 * any line opens the app and no button shows. It leaves a group that has a summary of its own as it is, and
 * shows only the one notice in it. [post] is for a notice that a service holds.
 */
internal fun NotificationManager.notifyApart(id: Int, notice: Notification.Builder, tag: String? = null, post: (Notification) -> Unit = { notify(tag, id, it) }) {
    post(notice.setGroup("$id $tag").build())
    if (activeNotifications.any { it.id == id + SUMMARY && it.tag == tag }) return
    // The notice itself makes the sound, if it has one.
    notice.setGroupSummary(true).setGroupAlertBehavior(Notification.GROUP_ALERT_CHILDREN).setAutoCancel(true).setOngoing(false)
    notify(tag, id + SUMMARY, notice.build())
}

/** A notice that a service holds goes with the app when Android ends it. Its summary stays, and would show in its place. */
internal fun NotificationManager.cancelLeftBehind() {
    val there = activeNotifications
    there.filter { left -> left.id >= SUMMARY && there.none { it.id == left.id - SUMMARY && it.tag == left.tag } }.forEach { cancel(it.tag, it.id) }
}

/** Takes away what [notifyApart] shows. */
internal fun NotificationManager.cancelApart(id: Int, tag: String? = null) {
    cancel(tag, id)
    cancel(tag, id + SUMMARY)
}
