package dev.orither

import android.app.Application
import android.content.Context
import dev.orither.feature.Features
import dev.orither.feature.setup.Staying
import dev.orither.feature.share.Targets
import dev.orither.feature.update.AfterUpdate

class OritherApp : Application() {
    /** Before the app's providers, one of which a setup over a cable calls, and all else that reads what it kept. */
    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        CleanStart.begin(this)
    }

    override fun onCreate() {
        super.onCreate()
        Features.install(this)
        Staying.begin(this)
        Targets.follow(this)
        AfterUpdate.watch(this)
    }
}
