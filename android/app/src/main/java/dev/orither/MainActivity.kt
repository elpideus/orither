package dev.orither

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import dev.orither.feature.share.Targets
import dev.orither.link.LinkService
import dev.orither.ui.LocalBackend
import dev.orither.ui.LocalMemory
import dev.orither.ui.Memory
import dev.orither.ui.OritherTheme
import dev.orither.ui.edgeToEdge
import dev.orither.ui.RealBackend
import dev.orither.ui.Root
import dev.orither.ui.guide.GuideActivity
import dev.orither.ui.splash

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        // The one it started with is for the splash.
        setTheme(R.style.Theme_Orither)
        super.onCreate(savedInstanceState)
        edgeToEdge()
        LinkService.start(this)
        // Once: not again as the screen turns, nor from Recents.
        if (savedInstanceState == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) pick(intent)
        splash(RealBackend.of(this).ready::value)
        setContent {
            CompositionLocalProvider(LocalBackend provides RealBackend.of(this), LocalMemory provides Memory.of(this)) {
                OritherTheme {
                    Root(guide = { startActivity(GuideActivity.intent(this, it?.whats?.first()?.id)) })
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        inFront = true
    }

    override fun onPause() {
        inFront = false
        super.onPause()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        pick(intent)
    }

    /** Uses the computer that was tapped on the app's icon. */
    private fun pick(intent: Intent) {
        Targets.of(this).tapped(intent.getStringExtra(Intent.EXTRA_SHORTCUT_ID))?.let(Memory.of(this)::pick)
    }

    companion object {
        /** Whether the person has this app in front of them. */
        @Volatile
        var inFront = false
            private set
    }
}
