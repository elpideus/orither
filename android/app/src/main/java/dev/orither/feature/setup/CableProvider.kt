package dev.orither.feature.setup

import android.app.KeyguardManager
import android.content.ContentProvider
import android.content.ContentValues
import android.net.Uri
import android.os.Binder
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import dev.orither.feature.Features
import dev.orither.feature.body
import dev.orither.link.Link
import dev.orither.ui.Memory
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.Serializable

private const val JOIN_WITHIN_MS = 45_000L
private const val START_WITHIN_S = 20L

/** The computer this phone was linked to, and whether the link lasts with nothing of Orither on screen. */
@Serializable
private data class Linked(val id: String, val name: String, val stays: Boolean)

/**
 * [Cable] as adb's shell reaches it: `content call --uri content://dev.orither.cable --method access`,
 * with `--arg` for the methods that take one. The answer is a bundle with `answer`, or `error` in words.
 */
class CableProvider : ContentProvider() {
    private val cable = Cable(
        locked = { checkNotNull(context).getSystemService(KeyguardManager::class.java).isDeviceLocked },
        link = { started { link(it) } },
        access = { started { runBlocking { Features.works.listGranted().toString() } } },
        turnOff = { started { Features.works.turnOff(it) } },
    )

    override fun onCreate() = true

    override fun call(method: String, arg: String?, extras: Bundle?): Bundle {
        val caller = Binder.getCallingUid()
        val identity = Binder.clearCallingIdentity()
        return try {
            val answer = cable.answer(caller, method, arg)
            Memory.of(checkNotNull(context)).setUpByCable()
            Bundle().apply { putString("answer", answer) }
        } catch (refusal: SecurityException) {
            throw refusal
        } catch (failure: Exception) {
            Bundle().apply { putString("error", failure.message ?: failure.toString()) }
        } finally {
            Binder.restoreCallingIdentity(identity)
        }
    }

    /** Runs [work] once the app has started: Android lets callers in while it still starts, on its main thread. */
    private fun <T> started(work: () -> T): T {
        val done = CountDownLatch(1)
        Handler(Looper.getMainLooper()).post(done::countDown)
        check(done.await(START_WITHIN_S, TimeUnit.SECONDS)) { "Orither did not start" }
        return work()
    }

    private fun link(key: String): String {
        val context = checkNotNull(context)
        // The link comes up either way, but without its service Android soon freezes the app.
        val stays = Staying.up(context)
        if (!stays) Link.start(context)
        val peer = runBlocking { withTimeout(JOIN_WITHIN_MS) { Link.join(key) } }
        Memory.of(context).welcome(peer.id)
        LinkedNotice.show(context, peer)
        return body(Linked(peer.id, peer.device.name, stays)).toString()
    }

    override fun query(uri: Uri, columns: Array<String>?, where: String?, arguments: Array<String>?, order: String?) = null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, where: String?, arguments: Array<String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, where: String?, arguments: Array<String>?) = 0
}
