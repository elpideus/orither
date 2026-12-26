package dev.orither.feature.helper

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** How long adbd may need to follow the setting. */
private const val SETTLE_MS = 3_000L
private const val LOOK_AT_ADBD_MS = 200L
private const val ANSWER_WITHIN_MS = 60_000L

/** Sooner than this nobody has read Android's question and answered it. */
private const val BEFORE_AN_ANSWER_MS = 2_000L

/** Android sees that it was turned off only if it stays so for a moment. */
private const val OFF_FOR_MS = 300L

/** How long adbd may need to open once the person allowed it. */
private const val OPENS_WITHIN_MS = 5_000L

/**
 * Android's question can outlast the wait, and an answer turns it on. After this long nobody
 * thinks of Orither any more, whoever turns it on.
 */
private const val LATE_ANSWER_MS = 60 * 60_000L

/** For this long Orither's own notice says to turn it on in Settings, so doing that is still because of Orither. */
internal const val ASKING_NOTICE_MS = 6 * 60_000L

/** How long a computer has to use what a late answer opened. */
private const val USED_WITHIN_MS = 30_000L

/** How often Android may ask again within one try, for a person who did not tick "Always allow on this network". */
private const val ASK_AGAIN = 2

/** Android's setting for Wireless debugging, and what it does with it. */
internal interface WirelessSetting {
    var isOn: Boolean

    /** Finds out whether it is on, where an app is not told: [isOn] is right after this. */
    suspend fun look()

    /** Each change of it, starting with the current state. */
    val changes: Flow<Unit>

    /**
     * Whether Android leaves it on while it asks, and after a no, as it does from 17 on. Only adbd's port says then
     * that it is allowed. Before 17 Android turns it off as it asks, and on again once the person allows it.
     */
    val staysOn: Boolean

    /** Says once that Android's question is on the screen. Only the engine can see that. */
    val questionShown: Flow<Unit>

    /** Says once that Android's question was on the screen and is gone. Only the engine can see that. */
    val questionClosed: Flow<Unit>

    /** Whether Android's question is on the screen now, or null without the engine. */
    suspend fun isAsking(): Boolean?

    /** Without a Wi-Fi, Android closes Wireless debugging and takes its question away. */
    val hasWifi: Boolean

    /** Says so when the phone leaves its Wi-Fi. */
    val wifiGone: Flow<Unit>

    /** adbd's port, or null when it has none in time. */
    suspend fun port(): Int?

    /** Whether adbd still takes connections on [port]. */
    suspend fun answers(port: Int): Boolean
}

/**
 * On disk: Wireless debugging is on, or may go on, only because of Orither. It holds the number of
 * the phone's start it was written in, and null is no note.
 */
internal interface WirelessNote {
    var boot: Int?
}

/** Whether the person did something on this phone a moment ago that lets Android ask them. One question uses it up. */
internal class Presence(private val lastsMs: Long, private val now: () -> Long) {
    @Volatile private var since: Long? = null
    @Volatile private var tapped = false

    val isHere get() = since?.let { now() - it < lastsMs } == true

    /** Whether what they did was a tap on this phone to have Android ask them, so that they expect its question. */
    val expects get() = isHere && tapped

    fun acted(tapped: Boolean = false) {
        this.tapped = tapped
        since = now()
    }

    fun used() {
        since = null
    }
}

/**
 * Wireless debugging, on only for as long as Orither needs it. Whatever ends that, it goes back
 * off: an answer of either kind, none, the app or the phone stopping. What the person turned on
 * themselves stays on. So the note is written before the setting, and goes after it.
 *
 * Nothing here runs at the same time as another call: [Helper] sees to that.
 */
internal class WirelessDebugging(
    private val setting: WirelessSetting,
    private val note: WirelessNote,
    private val boot: Int,
    private val scope: CoroutineScope,
    /** The person allowed it after Orither stopped waiting: a chance to use it. Must not wait for this class. */
    private val allowedLate: () -> Unit,
) {
    /** What came of turning it on. */
    enum class Answer(val open: Boolean) {
        /** It is on, and Android did not ask. */
        UNASKED(true),

        /** It is on, for now at least, because the person allowed it. */
        ALLOWED(true),

        /** The person refused. */
        CLOSED(false),
        NONE(false),
        NO_WIFI(false),
    }

    /** [port] is adbd's, where it is on and found. [isNew] when it was off before, so that Android had to decide. */
    data class On(val answer: Answer, val port: Int? = null, val isNew: Boolean = true) {
        /** Android opens it on this Wi-Fi without asking. Without a port, its question may only be late. */
        val isForGood get() = answer == Answer.UNASKED && isNew && port != null

        /** The person allowed it, with no word yet that they did for good. Where it was on before, that was the answer. */
        val isForNow get() = answer == Answer.ALLOWED || answer == Answer.UNASKED && !isNew && port != null
    }

    /** Watches what happens to the setting while nothing else here does. */
    private var watching: Job? = null

    /**
     * How many of Android's questions may be on the screen still, one under the other: it asks anew
     * each time, and does not take the last one away. Any of them turns it on when it is allowed.
     * From Android 17 on there is one at most.
     */
    private var questions = 0

    /** The person had it on before Orither turned it off and on, so it stays on where they allow it. */
    private var stays = false

    /** The app starts, and may have been stopped at any moment before. */
    suspend fun recover() {
        val written = note.boot ?: return
        setting.look()
        // A restart takes Android's question away.
        if (written == boot && mayBeAsking()) waitForLate() else off()
    }

    private suspend fun mayBeAsking(): Boolean =
        if (setting.staysOn) setting.isOn && setting.isAsking() != false && port() == null else !setting.isOn

    /**
     * Turns it on. On a network the person has not allowed for good, Android asks them, and opens it
     * only if they allow: see [WirelessSetting.staysOn]. [asked] hears of that at once, and
     * with [mayWait] this waits for the answer. Where it does not come to be on, nothing is left to undo.
     */
    suspend fun on(mayWait: Boolean, asked: () -> Unit = {}): On {
        watching?.cancelAndJoin()
        setting.look()
        // On, and closed all the same: nobody allowed it here, and Android asks only as it is turned on.
        if (setting.staysOn && setting.isOn && portUnasked() == null) return again(null, mayWait, asked)
        val isNew = !setting.isOn
        var on: On? = null
        try {
            if (isNew) {
                note.boot = boot
                if (setting.staysOn) {
                    // It may be on although nothing says so. Then it is closed, and turning it on would change nothing.
                    setting.isOn = false
                    delay(OFF_FOR_MS)
                }
                setting.isOn = true
            }
            on = opened(isNew, mayWait, asked)
            return on
        } finally {
            withContext(NonCancellable) {
                if (on?.answer?.open != true) stays = false
                when {
                    on?.answer?.open == true -> untilTheirs()
                    // Stopped in the middle: the question may still be there.
                    on == null && (if (setting.staysOn) questions > 0 else !setting.isOn) || on?.answer == Answer.NONE -> waitForLate()
                    else -> off()
                }
            }
        }
    }

    /**
     * Turns it on at [network] where Android does not ask, or where the person is there to answer:
     * an unexpected question teaches people to allow anything. Otherwise this is null, and nothing
     * was touched. A question that comes all the same is the last one there until the person does
     * something for it: [known] keeps that, also over a restart, and their [presence] is used up.
     */
    suspend fun onAt(
        network: String,
        known: NetworkMemory,
        presence: Presence,
        quiet: Boolean,
        starting: suspend () -> Unit = {},
        asked: () -> Unit = {},
    ): On? {
        if (!known.allowed(network) && (quiet || !presence.isHere)) return null
        starting()
        val on = on(mayWait = !quiet) {
            // Known at once, and not only after the answer: the phone may restart before there is one.
            known.learn(network, false)
            presence.used()
            asked()
        }
        if (on.isForGood) known.learn(network, true) else if (on.isForNow) known.untell(network)
        return on
    }

    private suspend fun opened(isNew: Boolean, mayWait: Boolean, asked: () -> Unit): On {
        // adbd has a port only where Android did not ask, and a slow phone takes seconds to turn it back off.
        val soon = if (setting.staysOn) withTimeoutOrNull(BEFORE_AN_ANSWER_MS) { portUnasked() } else null
        val unasked = soon ?: portUnasked()
        if (unasked == null && !setting.staysOn) withTimeoutOrNull(SETTLE_MS) { setting.changes.first { !setting.isOn } }
        if (unasked == null && !setting.hasWifi) return On(Answer.NO_WIFI).also { questions = 0 }
        if (setting.staysOn) {
            val isAsking = setting.isAsking()
            // The person may have been asked and have allowed it meanwhile: without the engine nothing says.
            if (unasked != null) return On(if (soon == null && isAsking == null) Answer.ALLOWED else Answer.UNASKED, unasked, isNew)
            if (!setting.isOn) return On(Answer.CLOSED)
            if (isAsking == false) return On(Answer.UNASKED, null, isNew)
        } else if (setting.isOn) {
            return On(Answer.UNASKED, unasked, isNew)
        }
        questions = if (setting.staysOn) 1 else questions + 1
        asked()
        if (!mayWait) return On(Answer.NONE)
        val answer = withTimeoutOrNull(ANSWER_WITHIN_MS) { answered() } ?: Answer.NONE
        if (answer == Answer.NO_WIFI) questions = 0 else if (answer != Answer.NONE) questions--
        return On(answer, if (answer.open) port() else null)
    }

    /** What comes of the question on the screen. */
    private suspend fun answered(): Answer =
        if (setting.staysOn) {
            merge(
                flow { while (setting.port() == null) delay(LOOK_AT_ADBD_MS); emit(Answer.ALLOWED) },
                setting.changes.filter { !setting.isOn }.map { Answer.CLOSED },
                setting.questionClosed.map { delay(OPENS_WITHIN_MS); Answer.CLOSED },
                setting.wifiGone.map { Answer.NO_WIFI },
            ).first()
        } else {
            merge(
                setting.changes.filter { setting.isOn }.map { Answer.ALLOWED },
                setting.questionClosed.map { Answer.CLOSED },
                setting.wifiGone.map { Answer.NO_WIFI },
            ).first()
        }

    /** Puts it back as it was before Orither turned it on, unless it is no longer Orither's doing. */
    suspend fun off() {
        watching?.cancelAndJoin()
        if (note.boot == null) return
        if (stays) {
            stays = false
            note.boot = null
            return
        }
        if (setting.isOn) setting.isOn = false
        // Android writes the setting once more as adbd gets its port, which may be only now.
        watching = scope.launch {
            withTimeoutOrNull(SETTLE_MS) { setting.changes.filter { setting.isOn }.collect { setting.isOn = false } }
            release()
        }
    }

    /**
     * Asks the person to allow it on this Wi-Fi, and says whether that is for good. Without the
     * tick Android forgets the answer at the next restart. [engineSays] which it was, or null
     * without the engine. Then only turning it off and on tells: Android asks again where the
     * person did not tick it, and they can now. It is off afterwards, unless they had it on and
     * allowed it.
     */
    suspend fun ask(engineSays: suspend () -> Boolean?, asked: () -> Unit = {}): Pair<Answer, Boolean> {
        setting.look()
        // On already, and for good. Otherwise Android decides anew: it asks only as it is turned on.
        if (setting.isOn && note.boot == null && engineSays() == true) return Answer.UNASKED to true
        var last = if (setting.isOn) again(null, mayWait = true, asked) else on(mayWait = true, asked)
        val first = last.answer
        try {
            var forGood = last.isForGood || last.answer == Answer.UNASKED && engineSays() == true
            var left = ASK_AGAIN
            while (last.answer == Answer.ALLOWED) {
                val said = engineSays()
                if (said != null || left-- == 0) {
                    forGood = said == true
                    break
                }
                last = again(last.port, mayWait = true, asked)
                forGood = last.isForGood
            }
            return first to forGood
        } finally {
            withContext(NonCancellable) { if (last.answer.open) off() }
        }
    }

    /** Turns it off and on, so that Android decides anew. */
    private suspend fun again(port: Int?, mayWait: Boolean, asked: () -> Unit): On {
        watching?.cancelAndJoin()
        if (note.boot == null) stays = true
        setting.isOn = false
        withTimeoutOrNull(SETTLE_MS) {
            while (port == null || setting.answers(port)) delay(LOOK_AT_ADBD_MS)
        }
        return on(mayWait, asked)
    }

    /** adbd's port, once it has one. Null when none comes in time, and as soon as the setting is off. */
    private suspend fun port(): Int? =
        merge(flow { emit(setting.port()) }, setting.changes.filter { !setting.isOn }.map<Unit, Int?> { null }).first()

    /** The same, and null also as soon as Android asks. */
    private suspend fun portUnasked(): Int? =
        if (setting.staysOn) merge(flow { emit(port()) }, setting.questionShown.map<Unit, Int?> { null }).first() else port()

    /** Someone else turning it off ends Orither's claim, so Orither never undoes what they do next. */
    private fun untilTheirs() {
        if (note.boot == null) return
        watching = scope.launch {
            setting.changes.first { !setting.isOn }
            release()
        }
    }

    /**
     * An answer that comes after the wait turns it on because of Orither, so it goes off again
     * after its use. The person may also turn it on in Settings meanwhile, for another computer:
     * then Android turns it back off first, and asks anew.
     */
    private fun waitForLate() {
        watching = scope.launch { lateAnswers() }
    }

    private suspend fun lateAnswers() {
        while (withTimeoutOrNull(LATE_ANSWER_MS) { isAnsweredLate() } == true) {
            questions--
            allowedLate()
            // Whoever uses it calls on() before this ends, and turns it off.
            delay(USED_WITHIN_MS)
            setting.isOn = false
            if (questions <= 0) break
        }
        // As long as its question was there. Off, a late yes would open it all the same, and nothing would say so.
        if (setting.staysOn) setting.isOn = false
        questions = 0
        note.boot = null
    }

    /** It is off, and what turns it on next is somebody else, unless a question from before may still be there. */
    private suspend fun release() {
        if (questions > 0 && setting.isAsking() != false) return lateAnswers()
        stays = false
        questions = 0
        note.boot = null
    }

    private suspend fun isAnsweredLate(): Boolean = if (setting.staysOn) isOpenedLate() else coroutineScope {
        val noticed = launch { delay(ASKING_NOTICE_MS) }
        while (true) {
            setting.changes.first { setting.isOn }
            port()
            if (setting.isOn || !noticed.isActive) break
        }
        noticed.cancel()
        setting.isOn
    }

    /** The same where it stays on meanwhile. */
    private suspend fun isOpenedLate(): Boolean {
        if (setting.isAsking() == false) return false
        if (answered() == Answer.ALLOWED) return true
        if (setting.isOn) return false
        // Orither's notice sends them to Settings, where turning it off and on has Android ask again.
        withTimeoutOrNull(ASKING_NOTICE_MS) { setting.changes.first { setting.isOn } } ?: return false
        return answered() == Answer.ALLOWED
    }
}
