package dev.orither.ui.guide

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import dev.orither.feature.access.Need
import dev.orither.ui.LocalBackend
import dev.orither.ui.LocalMemory
import dev.orither.ui.Memory
import dev.orither.ui.OritherTheme
import dev.orither.ui.edgeToEdge
import dev.orither.ui.RealBackend
import dev.orither.ui.Thing
import dev.orither.ui.ThingPage
import kotlinx.coroutines.launch

/**
 * The [Guide], over whatever the person was doing: for one thing, when a computer asks for it or a
 * switch on Orither's own pages needs it, or for all that is left. A thing with nothing to lead
 * through shows its page instead: only the person's own tap there turns on again what they turned off.
 */
class GuideActivity : ComponentActivity() {
    private val backend by lazy { RealBackend.of(this) }

    /** What the page of settings that is open now would turn on. */
    private var awaited: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        edgeToEdge()
        awaited = savedInstanceState?.getString(AWAITED)
        val thing = intent.getStringExtra(EXTRA_WHAT)?.let(Thing::of)
        setContent {
            val access by backend.access.collectAsState()
            // Decided as it opens: turning it on here goes on to whatever else is missing.
            var switch by rememberSaveable { mutableStateOf(thing != null && access.toDo(thing, backend.ownNeeds).isEmpty()) }
            CompositionLocalProvider(LocalBackend provides backend, LocalMemory provides Memory.of(this)) {
                OritherTheme {
                    if (thing != null && switch) {
                        ThingPage(thing, onBack = ::finish, onTurnOn = { switch = false })
                    } else {
                        Guide(thing, ::openPage, ::finish)
                    }
                }
            }
        }
        comeBackWhenDone()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(AWAITED, awaited)
    }

    private fun openPage(need: String) {
        awaited = need
        // Android asks this one itself, over whatever is on the screen.
        if (need == Need.NETWORK) backend.allowHere() else openFirst(backend.pages(need))
    }

    override fun onResume() {
        super.onResume()
        awaited = null
    }

    /**
     * The moment the switch is on, the guide comes back in front of the page with it, so that the
     * person need not find the way. Android allows it because the page was opened in Orither's own task.
     */
    private fun comeBackWhenDone() {
        lifecycleScope.launch {
            backend.access.collect { access ->
                val need = awaited ?: return@collect
                if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) || access.any { need in it.missing }) return@collect
                awaited = null
                startActivity(Intent(this@GuideActivity, GuideActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP))
            }
        }
    }

    companion object {
        /** One of the phone's own ids for what to lead through. Without it, everything that is left. */
        const val EXTRA_WHAT = "what"
        private const val AWAITED = "awaited"

        fun intent(context: Context, what: String? = null): Intent = Intent(context, GuideActivity::class.java).putExtra(EXTRA_WHAT, what)
    }
}
