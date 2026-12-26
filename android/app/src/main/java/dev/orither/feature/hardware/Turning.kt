package dev.orither.feature.hardware

import android.content.Context
import android.hardware.SensorManager
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.display.DisplayManager
import android.view.Display
import android.view.OrientationEventListener
import kotlin.math.abs
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged

internal const val QUARTER = 90

/** Halfway between two ways is 45 degrees off. A phone has to be past that for its pictures to turn, or a hand that shakes turns them back and forth. */
private const val KEPT_UP_TO = 60

/** The camera that films for computers, whoever captures it: scrcpy takes the first too. */
internal fun CameraManager.first(): String? = cameraIdList.firstOrNull()

/**
 * How far the pictures of [first] have to be turned clockwise to be the right way up, in degrees: now,
 * and each time the phone is turned. How it is held counts and not how its screen is drawn, which
 * people lock. Lying flat it is held no way, and the last one stays.
 */
internal fun turns(context: Context): Flow<Int> = callbackFlow {
    val cameras = context.getSystemService(CameraManager::class.java)
    val camera = cameras.first()?.let(cameras::getCameraCharacteristics)
    val sensor = camera?.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 0
    val lens = camera?.get(CameraCharacteristics.LENS_FACING)
    // Until the phone's sensor says more: the screen turns the other way than the phone.
    val screen = context.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY).rotation
    var held = (-screen * QUARTER).mod(360)
    trySend(turn(sensor, lens, held))
    // Often enough to know before the camera has its first picture.
    val listener = object : OrientationEventListener(context, SensorManager.SENSOR_DELAY_UI) {
        override fun onOrientationChanged(degrees: Int) {
            if (degrees == ORIENTATION_UNKNOWN) return
            held = held(degrees, held)
            trySend(turn(sensor, lens, held))
        }
    }
    listener.enable()
    awaitClose(listener::disable)
}.conflate().distinctUntilChanged()

/** Which of the four ways the phone is held, in degrees clockwise from upright: its sensor says [degrees], and it was [last] before. */
internal fun held(degrees: Int, last: Int): Int {
    val off = abs(degrees - last).let { minOf(it, 360 - it) }
    return if (off <= KEPT_UP_TO) last else ((degrees + QUARTER / 2) / QUARTER * QUARTER).mod(360)
}

/**
 * The turn for a camera whose sensor lies [sensor] degrees across the phone. One that looks at the
 * person sees the phone turn the other way, and one on a cable does not turn with it.
 */
internal fun turn(sensor: Int, lens: Int?, held: Int): Int = when (lens) {
    CameraCharacteristics.LENS_FACING_FRONT -> sensor - held
    CameraCharacteristics.LENS_FACING_EXTERNAL -> sensor
    else -> sensor + held
}.mod(360)
