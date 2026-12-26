package dev.orither.ui

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.core.app.ActivityOptionsCompat
import dev.orither.stage.FakeBackend
import dev.orither.stage.FakeBackend.Companion.peer
import kotlin.test.assertEquals
import org.junit.Rule
import org.junit.Test

/** What is picked goes to the computer that was tapped, whatever the page is about by then. */
class SendingTest {
    @get:Rule
    val rule = createComposeRule()
    private val gone = mutableListOf<Pair<List<Uri>, String>>()
    private var computer by mutableStateOf(peer("a", "Studio PC", "local"))
    private lateinit var sending: Sending
    private var asked = 0

    private val backend = object : Backend by FakeBackend() {
        override fun send(context: Context, files: List<Uri>, computer: String) {
            gone += files to computer
        }
    }

    private val registry = object : ActivityResultRegistry() {
        override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
            asked = requestCode
        }
    }

    private val file = Uri.parse("content://test/1")

    private fun picked(tap: Sending.() -> Unit, meanwhile: () -> Unit) {
        val pages = StateRestorationTester(rule)
        pages.setContent {
            val owner = object : ActivityResultRegistryOwner {
                override val activityResultRegistry = registry
            }
            CompositionLocalProvider(LocalBackend provides backend, LocalActivityResultRegistryOwner provides owner) { sending = rememberSending(computer) }
        }
        rule.runOnIdle { sending.tap() }
        meanwhile()
        pages.emulateSavedInstanceStateRestore()
        rule.runOnIdle { registry.dispatchResult(asked, Activity.RESULT_OK, Intent().setData(file)) }
        assertEquals(listOf(listOf(file) to "a"), gone)
    }

    private fun another() = rule.runOnIdle { computer = peer("b", "Laptop", "local") }

    @Test
    fun filesGoToTheComputerThatWasTapped() = picked({ files() }, ::another)

    @Test
    fun photosGoToTheComputerThatWasTapped() = picked({ photos() }, ::another)
}
