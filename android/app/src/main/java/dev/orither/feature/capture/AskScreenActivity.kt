package dev.orither.feature.capture

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts

/**
 * Android's own question whether the computer may show this phone's screen. It has nothing of its
 * own to show. A locked phone lights up and asks to be unlocked first, as the question does not show
 * before. Where adb has allowed the screen for good, Android answers without a word, locked or not.
 */
class AskScreenActivity : ComponentActivity() {
    private val question = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        if (result.resultCode != Activity.RESULT_OK || data == null) return@registerForActivityResult refuse()
        if (isFinishing) return@registerForActivityResult
        CaptureService.project(this, result.resultCode, data)
        finish()
    }
    private var asked = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        showing = this
        setTurnScreenOn(true)
        asked = savedInstanceState?.getBoolean(ASKED) == true
        if (asked) return
        val lock = getSystemService(KeyguardManager::class.java)
        if (intent.getBooleanExtra(ASKS, true) && lock.isKeyguardLocked) lock.requestDismissKeyguard(this, unlocking) else ask()
    }

    private val unlocking = object : KeyguardManager.KeyguardDismissCallback() {
        override fun onDismissSucceeded() = ask()
        override fun onDismissCancelled() = refuse()
        override fun onDismissError() = refuse()
    }

    private fun refuse() {
        // Dismissed: this answers a question nobody asks any more.
        if (isFinishing) return
        Projections.refused()
        finish()
    }

    private fun ask() {
        asked = true
        val manager = getSystemService(MediaProjectionManager::class.java)
        question.launch(
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                // The whole screen, so that the question does not first ask which app.
                manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
            } else {
                manager.createScreenCaptureIntent()
            },
        )
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(ASKED, asked)
    }

    override fun onDestroy() {
        if (showing === this) showing = null
        super.onDestroy()
    }

    companion object {
        private const val ASKED = "asked"
        private const val ASKS = "asks"
        private var showing: AskScreenActivity? = null

        /** Takes the question off the phone, if it is still there. */
        fun dismiss() = Handler(Looper.getMainLooper()).post { showing?.finishAndRemoveTask() }

        /** [asks] says whether the person will see a question. */
        fun intent(context: Context, asks: Boolean) = Intent(context, AskScreenActivity::class.java)
            .putExtra(ASKS, asks)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
    }
}
