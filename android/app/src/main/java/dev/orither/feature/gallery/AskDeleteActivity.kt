package dev.orither.feature.gallery

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import androidx.activity.ComponentActivity
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts.StartIntentSenderForResult
import androidx.annotation.RequiresApi
import dev.orither.link.Link

/**
 * Android's own question whether photos that a computer asked for may be deleted. Only a screen of the app can
 * bring it up, so this is one with nothing in it. Android deletes them itself once the person agrees.
 */
@RequiresApi(Build.VERSION_CODES.R)
class AskDeleteActivity : ComponentActivity() {
    private val question = registerForActivityResult(StartIntentSenderForResult()) {
        if (it.resultCode == RESULT_OK) Link.broadcast("gallery", Gallery.CHANGED)
        finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Made anew, as when the phone is turned, the question is still there.
        if (savedInstanceState != null) return
        val photos = intent.getStringArrayExtra(PHOTOS).orEmpty().map(::mediaUri)
        runCatching { question.launch(IntentSenderRequest.Builder(MediaStore.createDeleteRequest(contentResolver, photos)).build()) }.onFailure { finish() }
    }

    companion object {
        private const val PHOTOS = "photos"

        fun intent(context: Context, photos: List<String>): Intent =
            Intent(context, AskDeleteActivity::class.java).putExtra(PHOTOS, photos.toTypedArray())
    }
}
