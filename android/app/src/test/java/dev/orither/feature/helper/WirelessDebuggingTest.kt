package dev.orither.feature.helper

import dev.orither.feature.helper.WirelessDebugging.Answer
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeoutOrNull

/** Android as far as Wireless debugging goes, with a slow phone's delays. */
private class Phone(private val scope: CoroutineScope) : WirelessSetting, WirelessNote {
    private val state = MutableStateFlow(0)
    private var on = false
    private var deciding: Job? = null
    private var adbd: Int? = null
    private var ports = 40_000

    var trusted = false

    /** Android 17: it asks and leaves the setting alone. */
    override var staysOn = false
    val isOpen get() = adbd != null
    /** Android puts each question on top of the last. */
    private var open = 0
    val question get() = open > 0
    var questions = 0
        private set
    var engineSees = false

    /** Android is so busy that neither adbd nor its question comes in time. */
    var isDeaf = false
    override var hasWifi = true
        private set

    /** What Orither did, in order. */
    val done = mutableListOf<String>()

    override var boot: Int? = null
        set(value) {
            done += if (value == null) "forgotten" else "noted"
            field = value
        }

    override var isOn: Boolean
        get() = on
        set(value) {
            done += if (value) "on" else "off"
            set(value)
        }

    private fun set(value: Boolean) {
        on = value
        state.value++
        deciding?.cancel()
        if (isDeaf) return
        deciding = scope.launch {
            delay(if (opensAtOnce) 100.milliseconds else 2.seconds)
            when {
                !value -> adbd = null
                trusted -> start()
                else -> {
                    open = if (staysOn) 1 else open + 1
                    questions++
                    if (staysOn) state.value++ else write(false)
                }
            }
        }
    }

    private fun write(value: Boolean) {
        on = value
        state.value++
    }

    /** As a phone from 2025 does. */
    var opensAtOnce = false

    private suspend fun start() {
        if (!opensAtOnce) delay(1.seconds)
        adbd = ports++
        if (staysOn) return
        // Android writes the setting again once adbd has its port.
        delay(1.seconds)
        write(true)
    }

    fun answer(tick: Boolean) {
        check(question)
        open--
        trusted = trusted || tick
        if (staysOn) state.value++ else write(true)
        // Android 17 opens it also where it was turned off since.
        deciding = scope.launch { start() }
    }

    fun cancel() {
        open--
        state.value++
    }

    fun turn(value: Boolean) = set(value)

    fun leaveWifi() {
        hasWifi = false
        open = 0
        adbd = null
        deciding?.cancel()
        if (staysOn) state.value++ else write(false)
    }

    fun restart() {
        deciding?.cancel()
        open = 0
        adbd = null
    }

    override suspend fun look() {}

    override val changes: Flow<Unit> = state.map {}

    override val questionShown: Flow<Unit> = flow {
        if (!engineSees) awaitCancellation()
        state.first { question }
        emit(Unit)
    }

    override val questionClosed: Flow<Unit> = flow {
        if (!engineSees) awaitCancellation()
        state.first { question }
        state.first { !question }
        delay(1.seconds)
        emit(Unit)
    }

    override suspend fun isAsking(): Boolean? = question.takeIf { engineSees }

    override val wifiGone: Flow<Unit> = state.filter { !hasWifi }.map {}

    override suspend fun port(): Int? = withTimeoutOrNull(15.seconds) {
        delay(500)
        while (adbd == null) delay(100)
        adbd
    }

    override suspend fun answers(port: Int) = adbd == port
}

/** What one run of the app can do to the phone: nothing any more once it is killed, not even to clean up. */
private class Hands(private val phone: Phone) : WirelessSetting by phone, WirelessNote {
    var alive = true

    override var isOn: Boolean
        get() = phone.isOn
        set(value) {
            if (alive) phone.isOn = value
        }

    override var boot: Int?
        get() = phone.boot
        set(value) {
            if (alive) phone.boot = value
        }
}

/** What is on the phone's disk, which outlasts the app and a restart. */
internal class Disk : NetworkLists {
    private val lists = mutableMapOf<String, Set<String>>()

    override fun get(list: String) = lists[list].orEmpty()

    override fun set(list: String, networks: Set<String>) {
        lists[list] = networks
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class WirelessDebuggingTest {
    private lateinit var phone: Phone
    private lateinit var app: CoroutineScope
    private lateinit var hands: Hands
    private var late = 0

    private fun test(run: suspend TestScope.() -> Unit) = runTest(timeout = 20.seconds) {
        phone = Phone(backgroundScope)
        late = 0
        run()
    }

    /** Orither's app, in the phone's start number [boot]. */
    private fun TestScope.start(boot: Int = 1): WirelessDebugging {
        app = CoroutineScope(StandardTestDispatcher(testScheduler))
        hands = Hands(phone)
        return WirelessDebugging(hands, hands, boot, app) { late++ }
    }

    /** Android stops the app, which gets to do nothing more. */
    private fun kill() {
        hands.alive = false
        app.cancel()
    }

    /** It is off now and stays off, and Orither keeps no claim on what comes next. */
    private suspend fun staysOff() {
        delay(1.minutes)
        assertFalse(phone.isOn)
        assertNull(phone.boot)
    }

    private val engineIsOff: suspend () -> Boolean? = { null }

    @Test
    fun itIsWrittenDownBeforeItIsTurnedOn() = test {
        phone.trusted = true
        start().on(mayWait = false)
        assertEquals(listOf("noted", "on"), phone.done.take(2))
    }

    @Test
    fun usedAndTurnedOff() = test {
        phone.trusted = true
        val wireless = start()
        val on = wireless.on(mayWait = false)
        assertEquals(Answer.UNASKED, on.answer)
        assertNotNull(on.port)
        assertTrue(on.isForGood)
        wireless.off()
        staysOff()
    }

    @Test
    fun answeredWithTheTick() = test {
        val wireless = start()
        val asked = async { wireless.ask(engineIsOff) }
        delay(9.seconds)
        phone.answer(tick = true)
        assertEquals(Answer.ALLOWED to true, asked.await())
        assertEquals(1, phone.questions)
        staysOff()
    }

    @Test
    fun answeredWithoutTheTickAndroidAsksAgain() = test {
        val wireless = start()
        val asked = async { wireless.ask(engineIsOff) }
        repeat(3) {
            delay(15.seconds)
            phone.answer(tick = false)
        }
        assertEquals(Answer.ALLOWED to false, asked.await())
        assertEquals(3, phone.questions)
        staysOff()
    }

    @Test
    fun theTickAtTheSecondQuestionCounts() = test {
        val wireless = start()
        val asked = async { wireless.ask(engineIsOff) }
        delay(15.seconds)
        phone.answer(tick = false)
        delay(15.seconds)
        phone.answer(tick = true)
        assertEquals(Answer.ALLOWED to true, asked.await())
        staysOff()
    }

    @Test
    fun theEngineSaysWhetherItWasTicked() = test {
        val wireless = start()
        val asked = async { wireless.ask({ phone.trusted }) }
        delay(9.seconds)
        phone.answer(tick = false)
        assertEquals(Answer.ALLOWED to false, asked.await())
        assertEquals(1, phone.questions)
        staysOff()
    }

    @Test
    fun cancelWithTheEngine() = test {
        phone.engineSees = true
        val wireless = start()
        val asked = async { wireless.ask(engineIsOff) }
        delay(9.seconds)
        phone.cancel()
        assertEquals(Answer.CLOSED to false, asked.await())
        staysOff()
    }

    @Test
    fun noAnswerAtAll() = test {
        assertEquals(Answer.NONE to false, start().ask(engineIsOff))
        assertFalse(phone.isOn)
        delay(1.hours)
        staysOff()
        assertEquals(0, late)
        // What the person does much later is theirs.
        phone.turn(true)
        phone.trusted = true
        delay(1.hours)
        assertTrue(phone.isOn)
    }

    @Test
    fun anAnswerAfterTheWait() = test {
        val wireless = start()
        assertEquals(Answer.NONE, wireless.on(mayWait = true).answer)
        delay(10.minutes)
        phone.answer(tick = true)
        delay(10.seconds)
        assertEquals(1, late)
        // Someone uses it, and it goes off after that.
        assertEquals(Answer.UNASKED, wireless.on(mayWait = true).answer)
        delay(1.minutes)
        assertTrue(phone.isOn)
        wireless.off()
        staysOff()
    }

    @Test
    fun anAnswerAfterTheWaitThatNobodyUses() = test {
        start().on(mayWait = false)
        delay(10.minutes)
        phone.answer(tick = false)
        delay(10.seconds)
        assertTrue(phone.isOn)
        staysOff()
    }

    @Test
    fun theFirstQuestionIsAllowedAfterTheSecond() = theFirstQuestionIsAllowed(engine = false)

    @Test
    fun theFirstQuestionIsAllowedAfterTheSecondWithTheEngine() = theFirstQuestionIsAllowed(engine = true)

    private fun theFirstQuestionIsAllowed(engine: Boolean) = test {
        val wireless = start()
        phone.engineSees = engine
        assertEquals(Answer.NONE, wireless.on(mayWait = true).answer)
        val again = async { wireless.on(mayWait = true) }
        delay(9.seconds)
        phone.answer(tick = true)
        assertEquals(Answer.ALLOWED, again.await().answer)
        wireless.off()
        delay(20.seconds)
        assertFalse(phone.isOn)
        // The one that was under it.
        phone.answer(tick = true)
        staysOff()
        // There is none left, so this is the person's own.
        phone.turn(true)
        delay(1.hours)
        assertTrue(phone.isOn)
    }

    @Test
    fun theFirstQuestionIsRefusedAfterTheSecond() = test {
        val wireless = start()
        phone.engineSees = true
        wireless.on(mayWait = true)
        val again = async { wireless.on(mayWait = true) }
        delay(9.seconds)
        phone.answer(tick = true)
        again.await()
        wireless.off()
        phone.cancel()
        // The engine sees that none is left, so the claim does not last an hour.
        staysOff()
        assertEquals(0, late)
    }

    @Test
    fun twoQuestionsLeftAreBothAllowed() = test {
        val wireless = start()
        repeat(2) { assertEquals(Answer.NONE, wireless.on(mayWait = true).answer) }
        for (n in 1..2) {
            delay(2.minutes)
            assertFalse(phone.isOn)
            phone.answer(tick = false)
            delay(10.seconds)
            assertEquals(n, late)
        }
        staysOff()
    }

    @Test
    fun turnedOnInSettingsLongAfterTheQuestionIsForAnotherComputer() = test {
        assertEquals(Answer.NONE, start().on(mayWait = true).answer)
        phone.cancel()
        delay(20.minutes)
        phone.turn(true)
        delay(10.seconds)
        phone.answer(tick = true)
        delay(3.hours)
        assertTrue(phone.isOn)
        assertEquals(0, late)
    }

    @Test
    fun turnedOnInSettingsBecauseTheNoticeSaysSo() = test {
        assertEquals(Answer.NONE, start().on(mayWait = true).answer)
        phone.cancel()
        delay(2.minutes)
        phone.turn(true)
        delay(10.seconds)
        phone.answer(tick = true)
        delay(10.seconds)
        assertEquals(1, late)
        staysOff()
    }

    @Test
    fun theAppIsKilledWhileItIsOn() = test {
        phone.trusted = true
        start().on(mayWait = false)
        kill()
        delay(3.hours)
        assertTrue(phone.isOn)
        start().recover()
        staysOff()
    }

    @Test
    fun theAppIsKilledWhileAndroidAsks() = test {
        val wireless = start()
        app.launch { wireless.ask(engineIsOff) }
        delay(9.seconds)
        kill()
        // Answered while no Orither is there.
        phone.answer(tick = true)
        delay(1.minutes)
        assertTrue(phone.isOn)
        start().recover()
        staysOff()
    }

    @Test
    fun theAppIsKilledAndBackBeforeTheAnswer() = test {
        val wireless = start()
        app.launch { wireless.ask(engineIsOff) }
        delay(9.seconds)
        kill()
        start().recover()
        delay(1.minutes)
        phone.answer(tick = true)
        delay(5.seconds)
        assertEquals(1, late)
        staysOff()
    }

    @Test
    fun theTryIsGivenUpInTheMiddle() = test {
        val wireless = start()
        val asked = launch { wireless.ask(engineIsOff) }
        delay(9.seconds)
        asked.cancelAndJoin()
        phone.answer(tick = true)
        staysOff()
        phone.trusted = true
        val again = launch { wireless.on(mayWait = false); awaitCancellation() }
        delay(500)
        again.cancelAndJoin()
        staysOff()
    }

    @Test
    fun thePhoneRestartsInTheMiddle() = test {
        phone.trusted = true
        start(boot = 1).on(mayWait = false)
        kill()
        phone.restart()
        delay(3.hours)
        // Android may have it on still.
        assertTrue(phone.isOn)
        start(boot = 2).recover()
        staysOff()
    }

    @Test
    fun aRestartTakesTheQuestionAway() = test {
        val wireless = start(boot = 1)
        app.launch { wireless.ask(engineIsOff) }
        delay(9.seconds)
        kill()
        phone.restart()
        start(boot = 2).recover()
        delay(1.minutes)
        // So this is the person's own.
        phone.trusted = true
        phone.turn(true)
        delay(1.hours)
        assertTrue(phone.isOn)
        assertEquals(0, late)
    }

    @Test
    fun theWifiGoesWhileAndroidAsks() = test {
        val wireless = start()
        val asked = async { wireless.ask(engineIsOff) }
        delay(9.seconds)
        phone.leaveWifi()
        assertEquals(Answer.NO_WIFI to false, asked.await())
        staysOff()
    }

    @Test
    fun theWifiGoesWhileItIsOn() = test {
        phone.trusted = true
        val wireless = start()
        wireless.on(mayWait = false)
        phone.leaveWifi()
        delay(1.seconds)
        assertNull(phone.boot)
        wireless.off()
        staysOff()
    }

    @Test
    fun whatThePersonTurnedOnStaysOn() = test {
        phone.trusted = true
        phone.turn(true)
        delay(5.seconds)
        val wireless = start()
        wireless.recover()
        val on = wireless.on(mayWait = true)
        // It says nothing of whether Android would ask.
        assertFalse(on.isForGood)
        wireless.off()
        assertEquals(Answer.UNASKED to true, wireless.ask({ true }))
        kill()
        start(boot = 2).recover()
        delay(1.hours)
        assertTrue(phone.isOn)
        assertEquals(emptyList(), phone.done)
    }

    @Test
    fun whatThePersonTurnsOffAndOnMeanwhileIsTheirs() = test {
        phone.trusted = true
        val wireless = start()
        wireless.on(mayWait = false)
        delay(5.seconds)
        phone.turn(false)
        delay(5.seconds)
        phone.turn(true)
        delay(5.seconds)
        wireless.off()
        delay(1.hours)
        assertTrue(phone.isOn)
    }

    @Test
    fun androidsSecondWriteDoesNotLeaveItOn() = test {
        phone.trusted = true
        val wireless = start()
        wireless.on(mayWait = false)
        // adbd has its port, and Android has not written it yet.
        wireless.off()
        phone.turn(true)
        staysOff()
    }

    @Test
    fun aQuestionIsExpectedOnlyByWhoeverTappedForItHere() = runTest {
        val presence = presence()
        presence.acted(tapped = true)
        // Longer than Orither checks what came of the tap: a computer may be slow.
        delay(1.minutes)
        assertTrue(presence.expects)
        presence.used()
        assertFalse(presence.expects)
        presence.acted(tapped = true)
        presence.acted()
        assertFalse(presence.expects, "they asked at the computer since")
        presence.acted(tapped = true)
        delay(6.minutes)
        assertFalse(presence.expects)
    }

    private val disk = Disk()

    private fun TestScope.presence() = Presence(5.minutes.inWholeMilliseconds) { testScheduler.currentTime }

    /** A computer tries by itself, as it does after a restart and whenever the link comes back. */
    private suspend fun WirelessDebugging.tried(presence: Presence, quiet: Boolean = false) =
        onAt("home", NetworkMemory(disk), presence, quiet)

    /** Whatever tries by itself from here on, over restarts of the phone, brings no question. */
    private suspend fun TestScope.asksNoMore() {
        val asked = phone.questions
        for (boot in 2..4) {
            phone.restart()
            val wireless = start(boot)
            wireless.recover()
            for (quiet in listOf(false, true)) {
                assertNull(wireless.tried(presence(), quiet))
                delay(1.hours)
            }
            kill()
        }
        assertEquals(asked, phone.questions)
        assertFalse(phone.isOn)
    }

    @Test
    fun afterRevokeARefusedQuestionIsTheLast() = test {
        NetworkMemory(disk).learn("home", true)
        phone.engineSees = true
        val wireless = start()
        val tried = async { wireless.tried(presence()) }
        delay(9.seconds)
        phone.cancel()
        assertEquals(Answer.CLOSED, tried.await()?.answer)
        assertEquals(1, phone.questions)
        asksNoMore()
    }

    @Test
    fun afterRevokeAQuestionLeftAloneIsTheLast() = test {
        for (quiet in listOf(false, true)) {
            NetworkMemory(disk).learn("home", true)
            assertEquals(Answer.NONE, start().tried(presence(), quiet)?.answer)
            asksNoMore()
        }
        assertEquals(2, phone.questions)
    }

    @Test
    fun thePhoneGoesOffWhileTheQuestionIsThere() = test {
        NetworkMemory(disk).learn("home", true)
        val wireless = start()
        app.launch { wireless.tried(presence()) }
        delay(9.seconds)
        kill()
        assertEquals(1, phone.questions)
        asksNoMore()
    }

    @Test
    fun oneTapIsGoodForOneQuestion() = test {
        phone.engineSees = true
        val wireless = start()
        val presence = presence()
        assertNull(wireless.tried(presence))
        presence.acted()
        val first = async { wireless.tried(presence) }
        delay(9.seconds)
        phone.cancel()
        assertEquals(Answer.CLOSED, first.await()?.answer)
        // The second computer, a moment after the person said no to the first.
        assertNull(wireless.tried(presence))
        assertEquals(1, phone.questions)
        presence.acted()
        phone.trusted = true
        assertEquals(true, wireless.tried(presence)?.isForGood)
        wireless.off()
        // And now by itself.
        delay(1.hours)
        assertEquals(true, wireless.tried(presence)?.isForGood)
    }

    /** The quiet notice comes once for each Wi-Fi: a yes that lasts until the restart is no reason to keep quiet after it. */
    @Test
    fun aYesWithoutTheTickMayBeAskedForOnceMoreAndANoMayNot() = test {
        phone.engineSees = true
        val known = NetworkMemory(disk)
        val wireless = start()
        val presence = presence()
        suspend fun answered(answer: () -> Unit): Answer? {
            known.told("home")
            presence.acted()
            val tried = async { wireless.tried(presence) }
            delay(9.seconds)
            answer()
            return tried.await()?.answer.also { wireless.off() }
        }
        assertEquals(Answer.CLOSED, answered { phone.cancel() })
        assertFalse(known.untold("home"))
        assertEquals(Answer.NONE, answered {})
        assertFalse(known.untold("home"))
        phone.cancel()
        delay(2.hours)
        assertEquals(Answer.ALLOWED, answered { phone.answer(tick = false) })
        assertTrue(known.untold("home"))
        assertFalse(known.allowed("home"))
    }

    @Test
    fun withoutAPortNothingSaysItIsAllowed() = test {
        phone.isDeaf = true
        val on = start().on(mayWait = false)
        assertEquals(Answer.UNASKED, on.answer)
        assertNull(on.port)
        assertFalse(on.isForGood)
    }

    /** On before Orither came, and nobody allowed it for good, as after "Revoke". On Android 17 it need not even be open. */
    private suspend fun onBefore(on17: Boolean) {
        phone.staysOn = on17
        phone.engineSees = true
        phone.turn(true)
        delay(5.seconds)
        if (on17) phone.cancel() else phone.answer(tick = false)
        delay(5.seconds)
        assertTrue(phone.isOn)
        assertEquals(!on17, phone.isOpen)
        phone.done.clear()
    }

    private fun TestScope.asking(wireless: WirelessDebugging, asked: () -> Unit = {}) = async { wireless.ask({ phone.trusted }, asked) }

    @Test
    fun whatWasOnButNotForGoodIsAskedAboutAndStaysOnAfterAYes() {
        for (on17 in listOf(false, true)) test {
            onBefore(on17)
            val wireless = start()
            var asked = 0
            val asking = asking(wireless) { asked++ }
            delay(12.seconds)
            assertEquals(1, asked)
            assertTrue(phone.question)
            phone.answer(tick = true)
            assertEquals(Answer.ALLOWED to true, asking.await())
            assertEquals(1, asked)
            delay(1.hours)
            assertTrue(phone.isOn && phone.isOpen)
            assertNull(phone.boot)
            // And from then on there is nothing to ask.
            phone.done.clear()
            assertEquals(Answer.UNASKED to true, asking(wireless) { asked++ }.await())
            assertEquals(1, asked)
            assertEquals(emptyList(), phone.done)
        }
    }

    @Test
    fun whatWasOnButNotForGoodIsOffAfterANo() {
        for (on17 in listOf(false, true)) test {
            onBefore(on17)
            val asking = asking(start())
            delay(12.seconds)
            phone.cancel()
            assertEquals(Answer.CLOSED to false, asking.await())
            staysOff()
            assertFalse(phone.isOpen)
        }
    }

    @Test
    fun whatWasOnButNotForGoodIsOffWithoutAnAnswer() {
        for (on17 in listOf(false, true)) test {
            onBefore(on17)
            assertEquals(Answer.NONE to false, asking(start()).await())
            phone.cancel()
            delay(1.hours)
            staysOff()
            assertFalse(phone.isOpen)
        }
    }

    private fun testOn17(engine: Boolean, run: suspend TestScope.() -> Unit) = test {
        phone.staysOn = true
        phone.engineSees = engine
        run()
    }

    @Test
    fun on17WithoutTheEngineOnlyAQuickPortIsForGood() = testOn17(engine = false) {
        phone.trusted = true
        val wireless = start()
        // Slower than this fake opens it, somebody may have been asked.
        assertEquals(Answer.ALLOWED, wireless.on(mayWait = true).answer)
        wireless.off()
        staysOff()
        phone.opensAtOnce = true
        assertTrue(wireless.on(mayWait = true).isForGood)
        wireless.off()
        staysOff()
        assertEquals(0, phone.questions)
    }

    @Test
    fun on17WithoutTheEngineTheQuestionIsKnownByWhatDoesNotCome() = testOn17(engine = false) {
        phone.opensAtOnce = true
        val wireless = start()
        var asked = 0
        val asking = async { wireless.ask(engineIsOff) { asked++ } }
        delay(20.seconds)
        assertEquals(1, asked)
        phone.answer(tick = true)
        // Turned off and on, it opens sooner than anybody could answer.
        assertEquals(Answer.ALLOWED to true, asking.await())
        assertEquals(1, phone.questions)
        staysOff()
        assertFalse(phone.isOpen)
    }

    @Test
    fun on17TheTickCountsAndSoDoesItsAbsence() {
        for (tick in listOf(true, false)) testOn17(engine = true) {
            val asking = asking(start())
            delay(9.seconds)
            phone.answer(tick)
            assertEquals(Answer.ALLOWED to tick, asking.await())
            assertEquals(1, phone.questions)
            staysOff()
            assertFalse(phone.isOpen)
        }
    }

    @Test
    fun on17ANoIsSeen() = testOn17(engine = true) {
        val asking = asking(start())
        delay(9.seconds)
        phone.cancel()
        assertEquals(Answer.CLOSED to false, asking.await())
        staysOff()
    }

    @Test
    fun on17ALateYesIsUsedAndClosed() {
        for (engine in listOf(false, true)) testOn17(engine) {
            assertEquals(Answer.NONE, start().on(mayWait = true).answer)
            delay(10.minutes)
            // Off, it would open all the same, and nobody would know.
            assertTrue(phone.isOn && !phone.isOpen)
            phone.answer(tick = true)
            delay(20.seconds)
            assertEquals(1, late)
            staysOff()
            assertFalse(phone.isOpen)
        }
    }

    @Test
    fun on17ALateNoTurnsItOff() = testOn17(engine = true) {
        start().on(mayWait = true)
        delay(10.minutes)
        phone.cancel()
        staysOff()
        assertEquals(0, late)
    }

    @Test
    fun on17TurnedOffAndOnBecauseTheNoticeSaysSo() = testOn17(engine = false) {
        start().on(mayWait = true)
        phone.cancel()
        delay(2.minutes)
        phone.turn(false)
        delay(3.seconds)
        phone.turn(true)
        delay(10.seconds)
        phone.answer(tick = true)
        delay(20.seconds)
        assertEquals(1, late)
        staysOff()
    }

    @Test
    fun on17TheAppIsKilledWhileAndroidAsks() = testOn17(engine = true) {
        val wireless = start()
        app.launch { wireless.ask(engineIsOff) }
        delay(9.seconds)
        kill()
        start().recover()
        delay(1.minutes)
        assertTrue(phone.isOn)
        phone.answer(tick = true)
        delay(10.seconds)
        assertEquals(1, late)
        staysOff()
        assertFalse(phone.isOpen)
    }

    @Test
    fun on17TheAppIsKilledWhileItIsOpen() = testOn17(engine = false) {
        phone.trusted = true
        start().on(mayWait = false)
        kill()
        start().recover()
        staysOff()
        assertEquals(0, late)
        // And over a restart of the phone.
        start().on(mayWait = false)
        kill()
        phone.restart()
        start(boot = 2).recover()
        staysOff()
    }

    @Test
    fun on17WithoutAWifiNobodyIsAsked() = testOn17(engine = false) {
        phone.leaveWifi()
        var asked = 0
        assertEquals(Answer.NO_WIFI, start().on(mayWait = true) { asked++ }.answer)
        assertEquals(0, asked)
        staysOff()
    }

    @Test
    fun on17AQuestionThatNobodyAnsweredIsTheLast() = testOn17(engine = false) {
        NetworkMemory(disk).learn("home", true)
        assertEquals(Answer.NONE, start().tried(presence())?.answer)
        asksNoMore()
    }
}
