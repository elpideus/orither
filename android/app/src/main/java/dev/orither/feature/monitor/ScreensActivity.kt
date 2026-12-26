package dev.orither.feature.monitor

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import dev.orither.link.LinkService
import dev.orither.ui.ComputerScreens
import dev.orither.ui.OritherTheme

/**
 * The computer's screens, and the phone as its trackpad over them ([ComputerScreens]). An
 * activity of its own, so that turning the phone resizes the picture without starting it over.
 */
class ScreensActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        LinkService.start(this)
        enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val peer = intent.getStringExtra(EXTRA_PEER) ?: return finish()
        // Dark in any theme: light round a picture of a screen would drown it.
        setContent { OritherTheme(dark = true) { ComputerScreens(peer, onClose = ::finish) } }
    }

    companion object {
        const val EXTRA_PEER = "peer"

        fun start(context: Context, peer: String) {
            context.startActivity(Intent(context, ScreensActivity::class.java).putExtra(EXTRA_PEER, peer))
        }
    }
}
