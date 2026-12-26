package dev.orither.feature.control

import android.accessibilityservice.AccessibilityService
import android.content.ComponentName
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Build
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** The accessibility service, as Android's settings know it. Never rename it: the person's choice goes by this name. */
val CONTROL = ComponentName("dev.orither", ControlService::class.java.name)

/**
 * Lets a linked computer use this phone without debugging: it passes on touches, buttons and
 * typing, and while it is on Android lets Orither open things, the microphone and the camera with
 * nothing of Orither on screen. Off until the person turns it on, and only in the full edition.
 *
 * It asks Android for no more than that. It listens to no events, so it never learns what other
 * apps show or what the person does. From Android 13 on it cannot read the screen at all: typing
 * goes through Android's input method for accessibility. Before that, Android has no other way to
 * type than to change the text of the focused field, so there, and only then, it reads that field.
 */
class ControlService : AccessibilityService() {
    /** Puts text into the field that has the cursor. */
    internal val typing: Typing by lazy {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) MethodTyping { inputMethod } else FieldTyping(this)
    }
    private var dimmer: View? = null

    override fun onServiceConnected() {
        connected.value = this
    }

    /**
     * Makes the phone's own display as dark as it goes while a computer shows it, or gives it its
     * light back. The computer's picture stays bright. Only the engine can turn the display off.
     */
    internal fun dim(on: Boolean) = mainExecutor.execute {
        val windows = getSystemService(WindowManager::class.java)
        dimmer?.let { runCatching { windows.removeView(it) } }
        dimmer = null
        if (!on) return@execute
        val window = WindowManager.LayoutParams(
            1, 1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT,
        ).apply { screenBrightness = 0f }
        dimmer = View(this).takeIf { runCatching { windows.addView(it, window) }.isSuccess }
    }

    override fun onUnbind(intent: Intent?): Boolean {
        connected.value = null
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        connected.value = null
        super.onDestroy()
    }

    /** Never called: the service asks for no events. */
    override fun onAccessibilityEvent(event: AccessibilityEvent) = Unit

    override fun onInterrupt() = Unit

    companion object {
        private val connected = MutableStateFlow<ControlService?>(null)

        /**
         * The service while Android runs it. This, and not the switch in Android's settings, says
         * whether it works: some phones show it as on after they have stopped it.
         */
        val running: StateFlow<ControlService?> = connected
    }
}
