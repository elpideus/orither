package dev.orither.ui

import dev.orither.feature.access.Item
import dev.orither.feature.access.Limit
import dev.orither.feature.access.Need
import dev.orither.feature.access.State
import dev.orither.feature.access.What
import dev.orither.ui.guide.BLUETOOTH
import dev.orither.ui.guide.NOTICES
import dev.orither.ui.guide.Step
import dev.orither.ui.guide.left
import dev.orither.ui.guide.stepsFor
import dev.orither.ui.guide.toDo
import kotlin.test.Test
import kotlin.test.assertEquals

class ThingsTest {
    private fun phone(vararg missing: String) = listOf(
        Item(What.BACKGROUND, State.READY),
        Item(What.RESTARTS, if (missing.isEmpty()) State.READY else State.OFF, missing = missing.toList()),
    )

    @Test
    fun beingOnNoWifiIsNothingToTurnOn() {
        assertEquals(Standing.ON, phone(Need.WIFI).standing(Thing.CONNECTED))
        assertEquals(emptyList(), phone(Need.WIFI).needs(Thing.CONNECTED))
        assertEquals(listOf(Need.AUTOSTART), phone(Need.AUTOSTART, Need.WIFI).needs(Thing.CONNECTED))
    }

    @Test
    fun aRefusedRestartIsNoFullOnAndNothingToTurnOnHere() {
        val refused = phone(Need.EXTENDED)
        assertEquals(Standing.PARTLY, refused.standing(Thing.CONNECTED))
        assertEquals(emptyList(), refused.needs(Thing.CONNECTED))
        val without = listOf(Item(What.BACKGROUND, State.READY), Item(What.RESTARTS, State.NEVER))
        assertEquals(Standing.PARTLY, without.standing(Thing.CONNECTED))
        assertEquals(Standing.OFF, listOf(Item(What.BACKGROUND, State.OFF, missing = listOf(Need.BATTERY)), refused[1]).standing(Thing.CONNECTED))
    }

    @Test
    fun aWifiIsAllowedWhereThePersonLooksForItAndNowhereElse() {
        val here = phone(Need.NETWORK)
        assertEquals(Standing.PARTLY, here.standing(Thing.CONNECTED))
        assertEquals(listOf(Step.NETWORK), stepsFor(here.needs(Thing.CONNECTED)))
        assertEquals(emptyList(), here.left())
    }

    @Test
    fun aWifiIsOfferedOnHomeOnlyWhileTheHelperDoesNotRun() {
        assertEquals(true, phone(Need.NETWORK).waitsForWifi(Alone(supported = true, comesBack = true)))
        assertEquals(false, phone(Need.NETWORK).waitsForWifi(Alone(supported = true, comesBack = true, running = true)))
        assertEquals(false, phone(Need.WIFI).waitsForWifi(Alone(supported = true, comesBack = true)))
    }

    @Test
    fun nothingThatWaitsForTheHelperIsFullyOn() {
        val without = listOf(
            Item(What.APPS, State.READY),
            Item(What.APP_WINDOWS, State.OFF, missing = listOf(Need.EXTENDED)),
            Item(What.MESSAGES, State.READY, limits = listOf(Limit.NEW_ONLY)),
            Item(What.CLIPBOARD, State.READY, limits = listOf(Limit.BY_TAP)),
            Item(What.PHOTOS, State.READY),
        )
        val waiting = listOf(Thing.MESSAGES, Thing.APPS, Thing.CLIPBOARD)
        assertEquals(waiting, Thing.entries.filter { without.standing(it) == Standing.PARTLY })
        assertEquals(Standing.ON, without.standing(Thing.PHOTOS))
        // Nothing of it is a tap away here.
        assertEquals(emptyList(), without.left())

        // Before Android 11, and where the phone refused it, there is only the cable.
        val byCable = without + Item(What.RESTARTS, State.NEVER)
        assertEquals(Starter.CABLE, byCable.starter(Alone()))
        assertEquals(waiting, byCable.wantCable(Alone()))
        assertEquals(null, byCable.starter(Alone(running = true)))

        val back = Alone(supported = true, comesBack = true)
        assertEquals(Starter.COMPUTER, (without + phone()).starter(back))
        assertEquals(Starter.WIFI, (without + phone(Need.WIFI)).starter(back))
        // The person allows this Wi-Fi first, and Home asks them to.
        assertEquals(null, (without + phone(Need.NETWORK)).starter(back))
        assertEquals(emptyList(), (without + phone(Need.WIFI)).wantCable(back))
    }

    @Test
    fun theRestOfThePhotosCanStillBeAllowed() {
        val some = listOf(Item(What.PHOTOS, State.READY, limits = listOf(Limit.SOME_ONLY)))
        assertEquals(Standing.PARTLY, some.standing(Thing.PHOTOS))
        assertEquals(listOf(Step.PERMISSIONS), stepsFor(some.needs(Thing.PHOTOS)))
    }

    @Test
    fun orithersOwnPermissionsAreAskedForUnderStayingConnected() {
        val own = listOf(NOTICES, BLUETOOTH)
        // Nothing else is missing there, and it still leads through these.
        assertEquals(own, phone().toDo(Thing.CONNECTED, own))
        assertEquals(listOf(Step.AWAKE), stepsFor(phone().toDo(Thing.CONNECTED, own)))
        assertEquals(own, phone().toDo(null, own))
        assertEquals(emptyList(), phone().toDo(Thing.PHOTOS, own))
        assertEquals(emptyList(), phone().toDo(Thing.CONNECTED, emptyList()))
    }

    @Test
    fun theHelperIsNotMissedWhereNothingWaitsForIt() {
        val off = listOf(What.APPS, What.APP_WINDOWS, What.MESSAGES, What.CLIPBOARD).map { Item(it, State.OFF, missing = listOf(Need.TURNED_OFF)) }
        assertEquals(null, (off + phone(Need.EXTENDED)).starter(Alone(supported = true)))
    }

    @Test
    fun developerOptionsAreTurnedOnWhereAComputerAsksAndAreNoStepAfterLinking() {
        val off = phone(Need.DEVELOPER) + Item(What.APP_WINDOWS, State.OFF, missing = listOf(Need.EXTENDED))
        assertEquals(listOf(Step.DEVELOPER), stepsFor(off.needs(Thing.CONNECTED)))
        assertEquals(emptyList(), off.left())
        // And no cable brings the helper back.
        assertEquals(emptyList(), off.wantCable(Alone(supported = true, lacksDeveloper = true)))
    }
}
