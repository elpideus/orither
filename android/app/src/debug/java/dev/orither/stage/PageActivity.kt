package dev.orither.stage

import android.os.Bundle
import androidx.activity.ComponentActivity

/** Stands in for a page of the phone's settings: it is gone as soon as it shows. */
class PageActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.decorView.postDelayed(::finish, 300)
    }
}
