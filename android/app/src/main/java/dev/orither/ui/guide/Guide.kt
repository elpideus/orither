package dev.orither.ui.guide

import android.os.Build
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import dev.orither.R
import dev.orither.feature.access.Need
import dev.orither.ui.CableDrawing
import dev.orither.ui.Focused
import dev.orither.ui.Glyph
import dev.orither.ui.Group
import dev.orither.ui.LocalBackend
import dev.orither.ui.LocalMemory
import dev.orither.ui.MainButton
import dev.orither.ui.NavRow
import dev.orither.ui.Notice
import dev.orither.ui.Number
import dev.orither.ui.PlainButton
import dev.orither.ui.PlugPage
import dev.orither.ui.ProgressBar
import dev.orither.ui.QuietButton
import dev.orither.ui.Thing
import dev.orither.ui.pictureBeside
import dev.orither.ui.crowded
import dev.orither.ui.lowScreen
import dev.orither.ui.lacking
import dev.orither.ui.swap
import dev.orither.ui.wantCable
import kotlinx.coroutines.delay

/** How long a step says that it is done, before the next one takes its place. */
private const val DONE_SHOWN_MS = 900L

/** What the phone's settings changed takes a moment to show here, once the person is back. */
private const val SETTLES_MS = 600L

/** Android starts what is behind the accessibility switch within a second or two of the switch. */
private const val STARTS_MS = 5_000L

/**
 * After this long the person may have Android ask again, although Orither is still finding out what
 * they answered: without the helper it cannot see that they tapped "Cancel".
 */
private const val PATIENCE_MS = 12_000L

/** How much of the bar a step has as it begins: enough to see that there is one. */
private const val STARTED = 0.3f

/** What the screen shows of a step. */
private enum class Phase { DISCLOSE, UNLOCK, DO, AGAIN, STOPPED, ASK, DONE }

/** The phases with a drawing of what to do. */
private val DRAWN = setOf(Phase.UNLOCK, Phase.DO, Phase.AGAIN)

/**
 * Leads the person through what is left to turn on, one thing per screen: for [thing], or for
 * everything when it is null. Each screen moves on by itself once the phone says that it is done.
 * [open] opens the page of the phone's settings for a need.
 */
@Composable
internal fun Guide(thing: Thing?, open: (String) -> Unit, onDone: () -> Unit) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val brand = LocalBrand.current
    val access by backend.access.collectAsState()
    var visits by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        visits++
        backend.lookAgain()
        onPauseOrDispose {}
    }
    // These change only while the person is away from here.
    val own = remember(visits) { backend.ownNeeds }
    val needs = access.toDo(thing, own)
    val alone by backend.alone.collectAsState()
    val byCable = rememberSaveable { thing == null && access.cableLeads(alone, memory) }
    var byHand by rememberSaveable { mutableStateOf(!byCable) }
    // The steps are settled once, so that the bar only ever moves forward.
    val steps = rememberSaveable { ArrayList(stepsFor(if (thing == null) needs - memory.skipped else needs) - setOfNotNull(Step.FULL_APP.takeIf { byCable })) }
    var at by rememberSaveable { mutableIntStateOf(0) }
    if (!byHand && (needs.isNotEmpty() || access.wantCable(alone).isNotEmpty())) {
        ByCable(
            (access.lacking(needs) + access.wantCable(alone)).distinct().sorted(),
            onHand = { byHand = true }.takeIf { steps.isNotEmpty() },
            onSkip = {
                memory.skip(needs + CABLE)
                onDone()
            },
            onClose = onDone,
        )
        return
    }
    val step = steps.getOrNull(at).takeIf { byHand }
    if (step == null) {
        LaunchedEffect(Unit) { onDone() }
        return
    }
    val wanted = needs.filter(step::isFor)
    val next = {
        var after = at + 1
        while (after < steps.size && needs.none(steps[after]::isFor)) after++
        at = after
    }
    CompositionLocalProvider(LocalPhoneWords provides rememberPhoneWords(brand)) {
        // A step starts from nothing, whatever the one before it came to.
        key(at) {
            StepScreen(
                step = step,
                needs = wanted,
                locked = Need.RESTRICTED_SETTINGS in needs && (step == Step.CONTROL || step == Step.NOTIFICATIONS),
                progress = at to steps.size,
                visits = visits,
                open = open,
                onNext = next,
                onSkip = {
                    memory.skip(wanted)
                    next()
                },
                onClose = onDone,
            )
        }
    }
}

/** One go of the cable instead of all the steps: [things] is what it turns on. [onHand] goes through the steps after all. */
@Composable
private fun ByCable(things: List<Thing>, onHand: (() -> Unit)?, onSkip: () -> Unit, onClose: () -> Unit) {
    val close = stringResource(R.string.close)
    PlugPage(
        title = stringResource(R.string.by_cable_title),
        text = stringResource(R.string.by_cable_about, things.map { stringResource(it.title) }.joinToString()),
        top = { IconButton(onClose, Modifier.padding(4.dp).semantics { contentDescription = close }) { Glyph(R.drawable.ic_close) } },
        bottom = {
            onHand?.let { QuietButton(stringResource(R.string.by_cable_by_hand), Modifier.fillMaxWidth(), onClick = it) }
            PlainButton(stringResource(R.string.not_now), onClick = onSkip)
        },
    )
}

@Composable
private fun StepScreen(
    step: Step,
    needs: List<String>,
    locked: Boolean,
    progress: Pair<Int, Int>,
    visits: Int,
    open: (String) -> Unit,
    onNext: () -> Unit,
    onSkip: () -> Unit,
    onClose: () -> Unit,
) {
    val backend = LocalBackend.current
    val memory = LocalMemory.current
    val activity = LocalActivity.current
    val brand = LocalBrand.current
    /** What was on the way to being turned on when the person left for the phone's settings. */
    var sent by rememberSaveable { mutableStateOf<String?>(null) }
    var tries by rememberSaveable { mutableIntStateOf(0) }
    var agreed by rememberSaveable { mutableStateOf(false) }
    /** The restriction was in the way here, so all three parts show until the switch is on. */
    var unlocking by rememberSaveable { mutableStateOf(false) }
    /** Android no longer asks: only its own page for Orither still has the answer. */
    var silent by rememberSaveable { mutableStateOf(false) }
    /** The switch is on and nothing works behind it: the phone has stopped the service. */
    var stopped by rememberSaveable { mutableStateOf(false) }
    /** The switch is on, and what is behind it is about to start. */
    var starting by remember { mutableStateOf(false) }
    val answer = rememberAnswer(asking = sent == Need.NETWORK) {
        sent = null
        tries++
    }
    if (locked) unlocking = true
    val done = needs.isEmpty()
    // Remembered, so that what a finished step was about does not vanish from under its last words.
    val about = remember { needs }
    val words = wordsFor(step, needs.ifEmpty { about }, brand)

    LaunchedEffect(done) {
        if (done) {
            // Should it ever go off again, Home may say so.
            memory.want(about)
            delay(DONE_SHOWN_MS)
            onNext()
        }
    }
    LaunchedEffect(visits) {
        val need = sent?.takeIf { it != Need.AUTOSTART && it != Need.NETWORK }
        need?.let(backend::returned)
        // The person may have left again in the middle of it.
        starting = false
        delay(SETTLES_MS)
        if (step == Step.CONTROL && backend.accessibilityOn) {
            starting = need != null
            delay(STARTS_MS)
            starting = false
        }
        stopped = step == Step.CONTROL && backend.accessibilityOn
        if (need != null) {
            sent = null
            tries++
        }
    }
    // Android's refusal is part of the way: the switch's page opens then, for the sake of the restriction.
    val go = { need: String, page: String ->
        sent = need
        if (need == Need.NETWORK) answer.asked()
        open(page)
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { answers ->
        silent = activity != null && answers.any { (name, granted) -> !granted && !activity.shouldShowRequestPermissionRationale(name) }
        backend.lookAgain()
        when {
            Need.BATTERY in needs -> go(Need.BATTERY, Need.BATTERY)
            answers.values.any { !it } -> tries++
        }
    }
    val start = {
        val permissions = needs.mapNotNull(Need::permissionIn)
        when {
            permissions.isEmpty() -> go(needs.first(), needs.first())
            silent -> go(needs.first(), needs.first())
            else -> ask.launch(permissions.toTypedArray())
        }
    }
    val phase = when {
        done -> Phase.DONE
        step == Step.CONTROL && !agreed -> Phase.DISCLOSE
        stopped -> Phase.STOPPED
        unlocking -> Phase.UNLOCK
        sent == Need.AUTOSTART -> Phase.ASK
        // Not while Android's next question is open: nobody knows yet whether it is on.
        tries > 0 && sent != Need.NETWORK -> Phase.AGAIN
        else -> Phase.DO
    }

    val beside = pictureBeside()
    val picture: @Composable () -> Unit = {
        when {
            step == Step.FULL_APP -> CableDrawing(plugged = false, Modifier.padding(vertical = 16.dp))
            phase == Phase.UNLOCK && unlockPart(locked, backend.refusedOnce) == 1 -> RestrictedDrawing()
            else -> Drawing(step)
        }
    }
    Focused(
        // Each phase starts at its top, however far down the one before it was read.
        scroll = rememberSaveable(phase, saver = ScrollState.Saver) { ScrollState(0) },
        top = { GuideBar(progress, done, onClose) },
        picture = picture.takeIf { phase in DRAWN },
        bottom = {
            when (phase) {
                Phase.DONE -> Unit
                Phase.DISCLOSE -> MainButton(stringResource(R.string.disclosure_agree), Modifier.fillMaxWidth()) { agreed = true }
                Phase.UNLOCK -> UnlockButton(step, locked, backend.refusedOnce, words, go)
                Phase.ASK -> {
                    MainButton(stringResource(R.string.autostart_is_on), Modifier.fillMaxWidth()) {
                        sent = null
                        backend.returned(Need.AUTOSTART)
                    }
                    QuietButton(stringResource(R.string.autostart_open_again), Modifier.fillMaxWidth()) { go(Need.AUTOSTART, Need.AUTOSTART) }
                }
                Phase.STOPPED -> MainButton(words.action, Modifier.fillMaxWidth(), onClick = start)
                Phase.AGAIN -> StartButton(stringResource(if (step == Step.NETWORK) R.string.ask_again else R.string.try_again), starting || answer.awaited, start)
                Phase.DO -> StartButton(
                    if (answer.late) stringResource(R.string.ask_again) else words.action,
                    starting || answer.awaited,
                    if (step == Step.FULL_APP) onSkip else start,
                )
            }
            if (phase != Phase.DONE && step != Step.FULL_APP) PlainButton(stringResource(R.string.not_now), onClick = onSkip)
        },
    ) {
        AnimatedContent(phase, transitionSpec = { swap() }, label = "phase") { shown ->
            Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
                when (shown) {
                    Phase.DISCLOSE -> Disclosure()
                    Phase.UNLOCK -> Unlock(locked, backend.refusedOnce, words, picture.takeUnless { beside })
                    Phase.DO -> Do(words, picture.takeUnless { beside })
                    Phase.ASK -> Ask(words)
                    Phase.AGAIN -> Again(step, words, picture.takeUnless { beside })
                    Phase.STOPPED -> Stopped()
                    Phase.DONE -> Done(words)
                }
            }
        }
    }
}

/** What the person answers to a question of Android's that only Orither's core hears the answer to. */
private class Answer {
    /** How often Android was asked to ask. */
    var questions by mutableIntStateOf(0)

    /** It is about to be known. */
    var awaited by mutableStateOf(false)

    /** It takes so long that there may be none. */
    var late by mutableStateOf(false)

    fun asked() {
        questions++
        awaited = true
        late = false
    }
}

/** Follows the answer while Orither is [asking] for the network, and calls [onNo] once it was not a lasting yes. */
@Composable
private fun rememberAnswer(asking: Boolean, onNo: () -> Unit): Answer {
    val backend = LocalBackend.current
    val answer = remember { Answer() }
    val checking by backend.checkingNetwork.collectAsState()
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    // Android's question lies over the guide, and nobody waits for anything while it is open.
    val here = lifecycle.isAtLeast(Lifecycle.State.RESUMED)
    val no by rememberUpdatedState(onNo)
    LaunchedEffect(asking, checking, here, answer.questions) {
        answer.awaited = asking
        answer.late = false
        if (!asking || !here) return@LaunchedEffect
        if (checking) {
            delay(PATIENCE_MS)
            answer.late = true
        } else {
            backend.returned(Need.NETWORK)
            delay(SETTLES_MS)
            no()
        }
        answer.awaited = false
    }
    return answer
}

/** Starts the step. While Orither is [checking] another tap would only throw away what the person has just answered. */
@Composable
private fun StartButton(text: String, checking: Boolean, onClick: () -> Unit) {
    val words = if (checking) stringResource(R.string.checking) else text
    MainButton(words, Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }, busy = checking, onClick = onClick)
}

/** How far the guide is, and the way out of it. */
@Composable
private fun GuideBar(progress: Pair<Int, Int>, done: Boolean, onClose: () -> Unit) {
    val (at, count) = progress
    val part by animateFloatAsState((at + if (done) 1f else STARTED) / count, label = "progress")
    val close = stringResource(R.string.close)
    val where = stringResource(R.string.guide_progress, at + 1, count)
    Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 24.dp, top = 4.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        IconButton(onClose, Modifier.semantics { contentDescription = close }) { Glyph(R.drawable.ic_close) }
        if (count > 1) ProgressBar({ part }, where, Modifier.weight(1f))
    }
}

@Composable
private fun Headline(text: String) {
    val style = if (lowScreen()) MaterialTheme.typography.headlineSmallEmphasized else MaterialTheme.typography.headlineMediumEmphasized
    Text(text, Modifier.semantics { heading() }, style = style)
}

@Composable
private fun Body(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
}

/** What to do, in the fewest words, under a [picture] of it. */
@Composable
private fun Do(words: StepWords, picture: @Composable (() -> Unit)?) {
    val crowded = crowded()
    if (!crowded) Centred(picture)
    Headline(words.title)
    if (!crowded) Body(words.gain)
    words.hints.forEachIndexed { index, hint ->
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            if (words.hints.size > 1) Number(index + 1, color = MaterialTheme.colorScheme.primary)
            Text(hint, style = MaterialTheme.typography.titleMedium)
        }
    }
    // What to do stays in sight, and the rest is further down.
    if (crowded) {
        Body(words.gain)
        Centred(picture)
    }
}

@Composable
private fun Centred(picture: @Composable (() -> Unit)?) {
    picture?.let { Box(Modifier.fillMaxWidth(), Alignment.Center) { it() } }
}

/** The person came back and it is still off: the same thing, slower, one move at a time. */
@Composable
private fun Again(step: Step, words: StepWords, picture: @Composable (() -> Unit)?) {
    Headline(stringResource(R.string.again_title))
    Body(stringResource(if (step == Step.NETWORK) R.string.again_about_tick else R.string.again_about))
    Moves(words.moves)
    Centred(picture)
}

/** Some phones stop the service and leave its switch on, and only the switch starts it again. */
@Composable
private fun Stopped() {
    val phone = LocalPhoneWords.current
    Headline(stringResource(R.string.stopped_title))
    Body(stringResource(R.string.stopped_about))
    Moves(
        listOf(
            stringResource(R.string.move_find, phone.downloadedApps),
            stringResource(R.string.move_tap, stringResource(R.string.app_name)),
            stringResource(R.string.move_off_and_on, phone.useOrither),
        ),
    )
}

/** The phone does not tell whether Autostart is on, so the person does. */
@Composable
private fun Ask(words: StepWords) {
    Headline(stringResource(R.string.autostart_ask))
    Body(stringResource(R.string.autostart_ask_about))
    Moves(words.moves)
}

@Composable
private fun Moves(moves: List<String>) {
    Group { moves.forEachIndexed { index, move -> row { NavRow(move, number = index + 1, onClick = null) } } }
}

@Composable
private fun Done(words: StepWords) {
    Column(
        Modifier.fillMaxWidth().padding(top = if (lowScreen()) 0.dp else 72.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        Arrangement.spacedBy(20.dp),
        Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(88.dp).background(MaterialTheme.colorScheme.primary, CircleShape), Alignment.Center) {
            Glyph(R.drawable.ic_check, tint = MaterialTheme.colorScheme.onPrimary, size = 44.dp)
        }
        Text(stringResource(R.string.guide_on), style = MaterialTheme.typography.headlineMediumEmphasized, textAlign = TextAlign.Center)
        Text(words.title, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center)
    }
}

/** What the accessibility service does and does not do, read and agreed to before its switch. */
@Composable
private fun Disclosure() {
    Headline(stringResource(R.string.disclosure_title))
    Body(stringResource(R.string.disclosure_about))
    Group {
        row { NavRow(stringResource(R.string.disclosure_touch), icon = R.drawable.ic_pointer, onClick = null) }
        row { NavRow(stringResource(R.string.disclosure_open), icon = R.drawable.ic_open_out, onClick = null) }
        row { NavRow(stringResource(R.string.disclosure_hear), icon = R.drawable.ic_microphone, onClick = null) }
    }
    // Before Android 13 the only way to type for somebody is to change the text of the field they are in.
    Body(stringResource(if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) R.string.disclosure_reads_field else R.string.disclosure_reads_nothing))
    Body(stringResource(R.string.disclosure_android))
    Body(stringResource(R.string.disclosure_off))
    Notice(stringResource(R.string.disclosure_scam), icon = R.drawable.ic_warning)
}

/**
 * Android keeps some switches from apps that came from a file. The way round it is Android's own,
 * in a fixed order: it has to say no once before it offers to allow them.
 */
@Composable
private fun Unlock(locked: Boolean, refused: Boolean, words: StepWords, picture: @Composable (() -> Unit)?) {
    val phone = LocalPhoneWords.current
    val now = unlockPart(locked, refused)
    val crowded = crowded()
    Headline(stringResource(R.string.unlock_title))
    if (!crowded) Body(stringResource(R.string.unlock_about))
    val parts = listOf(
        stringResource(R.string.unlock_try) to stringResource(R.string.unlock_try_about),
        stringResource(R.string.unlock_allow) to
            stringResource(if (LocalBrand.current == Brand.SAMSUNG) R.string.unlock_allow_below else R.string.unlock_allow_menu, phone.restricted),
        stringResource(R.string.unlock_turn_on) to words.hints.joinToString(" "),
    )
    Group {
        parts.forEachIndexed { index, (title, about) ->
            row {
                val check: @Composable () -> Unit = { Glyph(R.drawable.ic_check, tint = MaterialTheme.colorScheme.primary) }
                // Only the part to do now is spelled out.
                NavRow(title, about = about.takeIf { index == now }, number = index + 1, trailing = check.takeIf { index < now }, onClick = null)
            }
        }
    }
    if (crowded) Body(stringResource(R.string.unlock_about))
    Centred(picture)
}

private fun unlockPart(locked: Boolean, refused: Boolean) = when {
    !locked -> 2
    refused -> 1
    else -> 0
}

@Composable
private fun UnlockButton(step: Step, locked: Boolean, refused: Boolean, words: StepWords, go: (String, String) -> Unit) {
    val switch = if (step == Step.CONTROL) Need.ACCESSIBILITY else Need.NOTIFICATION_ACCESS
    when (unlockPart(locked, refused)) {
        0 -> MainButton(stringResource(R.string.unlock_try_action), Modifier.fillMaxWidth()) { go(Need.RESTRICTED_SETTINGS, switch) }
        1 -> MainButton(stringResource(R.string.unlock_allow_action), Modifier.fillMaxWidth()) { go(Need.RESTRICTED_SETTINGS, Need.RESTRICTED_SETTINGS) }
        else -> MainButton(words.action, Modifier.fillMaxWidth()) { go(switch, switch) }
    }
}
