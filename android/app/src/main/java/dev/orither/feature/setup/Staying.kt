package dev.orither.feature.setup

import android.content.Context
import android.util.Log
import dev.orither.feature.Features
import dev.orither.feature.access.What
import dev.orither.feature.control.ControlService
import dev.orither.link.LinkService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/**
 * Brings the link's service up with nothing of Orither on screen. Android freezes an app without
 * one seconds after it was last used, and lets it start one from there only while the
 * accessibility service is on, or once battery saving leaves Orither alone. So this tries whenever
 * either comes true, which covers a phone being set up over a cable as well as Android starting the
 * app for its accessibility service after it was stopped.
 */
internal object Staying {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    fun begin(context: Context) {
        scope.launch {
            combine(Features.works.now, ControlService.running) { works, control -> works[What.BACKGROUND].state to (control != null) }
                .distinctUntilChanged()
                .collect { up(context) }
        }
    }

    /** Starts the service unless it runs. False if Android refuses, and the link then lasts only while Android leaves the app running. */
    fun up(context: Context): Boolean = LinkService.running || runCatching { LinkService.start(context) }
        .onFailure { Log.i("Orither", "the link cannot stay up yet: ${it.message}") }
        .isSuccess
}
