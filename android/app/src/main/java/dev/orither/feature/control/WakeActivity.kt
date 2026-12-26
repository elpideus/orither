package dev.orither.feature.control

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle

/** Turns the phone's screen on and is gone: since Android 14 an app has no other way that asks for nothing. */
class WakeActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setTurnScreenOn(true)
        setShowWhenLocked(true)
    }

    override fun onResume() {
        super.onResume()
        finish()
    }

    companion object {
        fun start(context: Context) {
            context.startActivity(Intent(context, WakeActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION))
        }
    }
}
