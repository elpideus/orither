package dev.orither.feature.hardware

import android.hardware.camera2.CameraCharacteristics.LENS_FACING_BACK
import android.hardware.camera2.CameraCharacteristics.LENS_FACING_EXTERNAL
import android.hardware.camera2.CameraCharacteristics.LENS_FACING_FRONT
import kotlin.test.Test
import kotlin.test.assertEquals

class TurningTest {
    /** Upright, then turned clockwise a quarter at a time. */
    private val ways = listOf(0, 90, 180, 270)

    private fun turns(sensor: Int, lens: Int?) = ways.map { turn(sensor, lens, it) }

    @Test
    fun aCameraOnTheBackTurnsWithThePhone() {
        assertEquals(listOf(90, 180, 270, 0), turns(90, LENS_FACING_BACK))
        // A few phones have it in upside down, and on tablets it often lies as the screen does.
        assertEquals(listOf(270, 0, 90, 180), turns(270, LENS_FACING_BACK))
        assertEquals(listOf(0, 90, 180, 270), turns(0, LENS_FACING_BACK))
        assertEquals(turns(90, LENS_FACING_BACK), turns(90, null))
    }

    @Test
    fun aCameraOnTheFrontTurnsTheOtherWay() {
        assertEquals(listOf(270, 180, 90, 0), turns(270, LENS_FACING_FRONT))
        assertEquals(listOf(90, 0, 270, 180), turns(90, LENS_FACING_FRONT))
    }

    @Test
    fun aCameraOnACableDoesNotTurnWithThePhone() {
        assertEquals(listOf(0, 0, 0, 0), turns(0, LENS_FACING_EXTERNAL))
    }

    @Test
    fun eachWayIsKnownFromAnyOther() {
        for (last in ways) for (way in ways) for (degrees in way - 25..way + 25) {
            assertEquals(way, held(degrees.mod(360), last), "$degrees after $last")
        }
    }

    @Test
    fun halfwayBetweenTwoWaysNothingTurnsBackAndForth() {
        for (last in ways) for (degrees in last - 60..last + 60) assertEquals(last, held(degrees.mod(360), last), "$degrees after $last")
        var held = 0
        val turned = listOf(40, 50, 44, 58, 61, 50, 40, 31, 29, 40, 61).map { held(it, held).also { now -> held = now } }
        assertEquals(listOf(0, 0, 0, 0, 90, 90, 90, 90, 0, 0, 90), turned)
    }
}
