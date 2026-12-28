package dev.orither.stage

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.produceState
import dev.orither.feature.screen.HandoffSheet
import dev.orither.ui.LocalBackend
import dev.orither.ui.LocalLooks
import dev.orither.ui.OritherTheme
import dev.orither.ui.edgeToEdge
import kotlinx.coroutines.delay

/**
 * The choice of the computer that takes the app in front, over whatever app that is:
 *
 *     adb shell am start -n dev.orither/.stage.PickerActivity
 *
 * `calm true` leaves the phone's own colours out, and `ready 2000` has the computers known only after so long.
 */
class PickerActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        edgeToEdge()
        val computers = listOf(FakeBackend.peer("studio", "Studio PC", "local"), FakeBackend.peer("laptop", "Travel laptop", "internet"))
        val backend = FakeBackend().apply { this.computers.value = computers }
        setContent {
            CompositionLocalProvider(LocalBackend provides backend, LocalLooks provides FakeLooks()) {
                OritherTheme(dynamic = !intent.getBooleanExtra("calm", false)) {
                    val known = produceState(false) {
                        delay(intent.getIntExtra("ready", 0).toLong())
                        value = true
                    }
                    HandoffSheet(computers.takeIf { known.value }, before = computers.size, "studio", onDismiss = ::finish) { finish() }
                }
            }
        }
    }
}
