package dev.orither.feature.share

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Icon
import android.os.Build
import android.util.Log
import androidx.compose.ui.graphics.Color
import androidx.core.content.edit
import androidx.core.graphics.createBitmap
import dev.orither.MainActivity
import dev.orither.R
import dev.orither.feature.devices.Computers
import dev.orither.feature.devices.Look
import dev.orither.feature.devices.look
import dev.orither.link.Link
import dev.orither.link.Peer
import dev.orither.ui.computerBitmap
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** The same as in `res/xml/shortcuts.xml`. */
private const val COMPUTER = "dev.orither.COMPUTER"

/** Android shows no more of one app. */
private const val MOST = 8

/** What each use before counts for at the next one. */
private const val FADES = 0.9f

/**
 * A computer in Android's share menu. Android knows it by [key], a secret of this phone's: what comes with it
 * was tapped there, where any app could name the computer itself. [score] says how much it is used.
 */
@Serializable
internal data class Target(val key: String, val score: Float = 0f)

/** Exactly [computers], each with the key it had. */
internal fun Map<String, Target>.onlyOf(computers: List<String>, key: () -> String = { UUID.randomUUID().toString() }) =
    computers.associateWith { this[it] ?: Target(key()) }

/** [computer] was sent something. What was used long ago counts for less and less. */
internal fun Map<String, Target>.used(computer: String) =
    mapValues { (id, target) -> target.copy(score = target.score * FADES + if (id == computer) 1f else 0f) }

/** A [computer] and what it looks like: a change of either is one to tell Android of. */
private class Shown(val computer: Peer, val look: Look?)

/** The linked computers in Android's share menu, the most used first. */
internal class Targets private constructor(private val context: Context) {
    private val memory = context.getSharedPreferences("targets", Context.MODE_PRIVATE)
    private val shortcuts = context.getSystemService(ShortcutManager::class.java)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))

    private var known: Map<String, Target>
        get() = runCatching { Json.decodeFromString<Map<String, Target>>(memory.getString(KNOWN, null) ?: "{}") }.getOrDefault(emptyMap())
        set(to) = memory.edit { putString(KNOWN, Json.encodeToString(to)) }

    /** The id of the computer that was tapped in Android's menu. */
    fun tapped(key: String?): String? = known.entries.firstOrNull { it.value.key == key }?.key

    fun sorted(computers: List<Peer>): List<Peer> = known.let { known -> computers.sortedByDescending { known[it.id]?.score ?: 0f } }

    /** Something was sent to [computer]. */
    fun used(computer: String) {
        scope.launch {
            known = known.used(computer)
            show(Link.peers.value)
            known[computer]?.let { shortcuts.reportShortcutUsed(it.key) }
        }
    }

    private fun follow() = scope.launch {
        // Before that no computer seems to be linked.
        Link.ready.first { it }
        combine(Link.peers, Computers.of(context).all) { computers, looks -> computers.map { Shown(it, looks[it.id]?.look) } }
            .distinctUntilChangedBy { all -> all.map { Triple(it.computer.id, it.computer.device.name, it.look) } }
            .collect { all -> show(all.map { it.computer }) }
    }

    /** Android may refuse, for one when an app changes them too often. The next change takes this one along. */
    private fun show(computers: List<Peer>) {
        known = known.onlyOf(computers.map { it.id })
        val targets = known
        runCatching {
            // One that somebody put on the home screen stays there, and says why it does nothing.
            val gone = shortcuts.pinnedShortcuts.map { it.id } - targets.values.mapTo(HashSet()) { it.key }
            if (gone.isNotEmpty()) shortcuts.disableShortcuts(gone, context.getString(R.string.target_gone))
            val first = sorted(computers).take(minOf(MOST, shortcuts.maxShortcutCountPerActivity))
            shortcuts.dynamicShortcuts = first.mapIndexed { rank, it -> shortcut(it, targets.getValue(it.id).key, rank) }
        }.onFailure { Log.w("Orither", "Android's share menu: ${it.message}") }
    }

    /**
     * Not a long-lived one, which is for conversations and may have no picture of its own. Android shows it on the
     * app's icon as well, where a tap opens Orither with that computer. It shows none at all that is kept from there.
     */
    private fun shortcut(computer: Peer, key: String, rank: Int) = ShortcutInfo.Builder(context, key)
        .setShortLabel(computer.device.name.ifBlank { context.getString(R.string.share_label) })
        .setIcon(Icon.createWithAdaptiveBitmap(pictureOf(computer)))
        .setCategories(setOf(COMPUTER))
        .setIntent(Intent(context, MainActivity::class.java).setAction(Intent.ACTION_MAIN).putExtra(Intent.EXTRA_SHORTCUT_ID, key))
        .setRank(rank)
        .build()

    /** What stands for [computer] there: Android cuts it to a circle or the like. */
    private fun pictureOf(computer: Peer): Bitmap {
        val density = context.resources.displayMetrics.density
        val whole = (108 * density).toInt()
        // A picture of one's own fills all of that; a drawing keeps clear of the edge.
        val own = Computers.of(context).all.value[computer.id]?.look?.picture != null
        val inset = ((if (own) 18 else 31) * density).toInt()
        val ground = context.getColor(if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) android.R.color.system_accent1_600 else R.color.launcher_background)
        return createBitmap(whole, whole).also { picture ->
            val canvas = Canvas(picture)
            canvas.drawColor(ground)
            canvas.drawBitmap(computerBitmap(context, computer.id, whole - 2 * inset, Color(ground)), inset.toFloat(), inset.toFloat(), null)
        }
    }

    companion object {
        private const val KNOWN = "known"

        @Volatile private var only: Targets? = null

        fun of(context: Context): Targets = only ?: synchronized(this) { only ?: Targets(context.applicationContext).also { only = it } }

        /** Keeps Android's share menu up to date from now on. */
        fun follow(context: Context) {
            of(context).follow()
        }
    }
}
