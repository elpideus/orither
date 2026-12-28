package dev.orither.stage

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.compose.setContent
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.ActivityOptionsCompat
import androidx.lifecycle.lifecycleScope
import dev.orither.feature.access.Item
import dev.orither.feature.access.Need
import dev.orither.feature.access.State
import dev.orither.feature.access.Use
import dev.orither.feature.access.What
import dev.orither.feature.hardware.Stop
import dev.orither.feature.input.InputWay
import dev.orither.ui.Finding
import dev.orither.ui.Alone
import dev.orither.ui.LocalBackend
import dev.orither.ui.LocalInputWay
import dev.orither.ui.LocalLooks
import dev.orither.ui.LocalMemory
import dev.orither.ui.Memory
import dev.orither.ui.OritherTheme
import dev.orither.ui.Plug
import dev.orither.ui.edgeToEdge
import dev.orither.ui.Root
import dev.orither.ui.ShareSheet
import dev.orither.ui.Thing
import dev.orither.ui.guide.BLUETOOTH
import dev.orither.ui.guide.Brand
import dev.orither.ui.guide.Guide
import dev.orither.ui.guide.LocalBrand
import dev.orither.ui.guide.NOTICES
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** States a phone and its computers can be in, by name. */
internal val scenes: Map<String, FakeBackend.(Brand) -> Unit> = mapOf(
    "ready" to {},
    "busy" to {
        busy()
        access.value = FakeBackend.phone(setOf(Need.BATTERY))
    },
    "showcase" to { showcase() },
    "showcase-busy" to {
        showcase()
        uses.value = listOf(
            Use(What.SCREEN, "studio", SystemClock.elapsedRealtime() - 250_000),
            Use(What.CAMERA, "studio", SystemClock.elapsedRealtime() - 70_000),
        )
    },
    "showcase-first" to {
        showcase()
        computers.value = emptyList()
    },
    "stopped" to {
        uses.value = listOf(Use(What.CAMERA, "a", SystemClock.elapsedRealtime() - 250_000))
        stopped.value = setOf(Stop("a", What.MICROPHONE))
    },
    "several" to { computers.value += listOf(FakeBackend.peer("b", "Work laptop", null), FakeBackend.peer("c", "Maria's MacBook with a long name", "internet")) },
    "fleet" to {
        val names = listOf("Work laptop" to "b", "Maria's MacBook with a long name" to "c", "Under the telly" to "mini", "Kitchen" to "whole", "Surface" to "surface", "Trying things out" to "machine", "Nobody knows" to "silent")
        computers.value += names.mapIndexed { at, (name, id) -> FakeBackend.peer(id, name, listOf("local", null, "internet")[at % 3]) }
    },
    "starting" to {
        computers.value = listOf(FakeBackend.peer("a", "Studio PC", null))
        connecting.value = true
    },
    "away" to { computers.value = listOf(FakeBackend.peer("a", "Studio PC", null)) },
    "leftovers" to { access.value = FakeBackend.phone(setOf(Need.BATTERY), autostart = true) },
    "elsewhere" to { access.value = FakeBackend.phone(setOf(Need.NETWORK)) },
    "restarted" to {
        access.value = FakeBackend.phone(setOf(Need.NETWORK), extended = false)
        alone.value = Alone(supported = true, comesBack = true)
    },
    "outside" to {
        access.value = FakeBackend.phone(setOf(Need.WIFI), extended = false)
        alone.value = Alone(supported = true, comesBack = true)
    },
    "old" to {
        access.value = FakeBackend.phone(extended = false).map { if (it.id == What.RESTARTS) Item(it.id, State.NEVER) else it }
        alone.value = Alone()
    },
    "refused" to {
        access.value = FakeBackend.phone().map { if (it.id == What.RESTARTS) it.copy(state = State.OFF, missing = listOf(Need.EXTENDED)) else it }
        ownNeeds = listOf(NOTICES)
    },
    "left" to { brand ->
        access.value = FakeBackend.phone(FakeBackend.everything, extended = false, autostart = brand.endsApps)
        ownNeeds = listOf(NOTICES, BLUETOOTH)
    },
    "file" to { access.value = FakeBackend.phone(FakeBackend.everything, extended = false, restricted = true) },
    "basic" to { access.value = FakeBackend.phone(FakeBackend.everything, extended = false, full = false) },
    "plain" to {
        access.value = FakeBackend.phone(extended = false)
        alone.value = Alone(supported = true)
        allow(What.MICROPHONE, false)
    },
    "developer" to {
        access.value = FakeBackend.phone(setOf(Need.DEVELOPER), extended = false)
        alone.value = Alone(supported = true, ready = true, lacksDeveloper = true)
    },
    "first" to { computers.value = emptyList() },
    "charges" to {
        computers.value = emptyList()
        plug.value = Plug.CHARGES
    },
    "plugged" to {
        computers.value = emptyList()
        plug.value = Plug.IN
    },
)

/**
 * Orither's screens on a stand-in phone, for looking at every state without a computer or a maker's
 * phone. Debug builds only:
 *
 *     adb shell am start -S -n dev.orither/.stage.StageActivity --es scene left --es brand xiaomi
 *
 * `scene` is one of [scenes], `brand` a maker, `found` what a check of the connection finds, `calm true`
 * leaves the phone's own colours out, `comes 2000` has the first computer answer after so long, `ready 2000` is a phone that
 * knows nothing for so long, `forgetful true` brings the person back from every page with nothing done, `new true` shows a computer that was just linked, `setup true` plays a cable being plugged in and
 * the setup after it, and `cabled true` is a phone that a cable has set up before.
 *
 * The scenes that begin with `showcase` are for pictures of the app: one computer, and nothing that nobody
 * would have. In every scene the trackpad finds a computer that obeys, and files or photos are picked by
 * themselves and take a moment to go.
 */
open class StageActivity : ComponentActivity() {
    internal val backend = FakeBackend()
    private val brand get() = intent.getStringExtra("brand").orEmpty()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        edgeToEdge()
        val scene = intent.getStringExtra("scene") ?: "ready"
        backend.apply { requireNotNull(scenes[scene]) { "no scene $scene, only ${scenes.keys}" }(Brand.of(brand)) }
        intent.getStringExtra("found")?.let { backend.found = Finding.valueOf(it.uppercase()) }
        backend.forgetful = intent.getBooleanExtra("forgetful", false)
        getSharedPreferences(MEMORY, MODE_PRIVATE).edit().clear().commit()
        val memory = Memory(this, MEMORY)
        val looks = FakeLooks()
        if (intent.getBooleanExtra("cabled", false)) memory.setUpByCable()
        if (intent.getBooleanExtra("new", false)) memory.welcome(backend.computers.value.first().id)
        intent.getIntExtra("comes", 0).takeIf { it > 0 }?.let { after ->
            lifecycleScope.launch {
                delay(after.toLong())
                backend.comes()
            }
        }
        intent.getIntExtra("ready", 0).takeIf { it > 0 }?.let { after ->
            backend.ready.value = false
            lifecycleScope.launch {
                delay(after.toLong())
                backend.ready.value = true
            }
        }
        if (intent.getBooleanExtra("setup", false)) lifecycleScope.launch { backend.setUp(memory) }
        var guide by mutableStateOf(intent.hasExtra("guide"))
        var thing by mutableStateOf(intent.getStringExtra("guide")?.let(Thing::of))
        setContent {
            CompositionLocalProvider(
                LocalBackend provides backend,
                LocalMemory provides memory,
                LocalLooks provides looks,
                LocalBrand provides Brand.of(brand),
                LocalInputWay provides Obeys,
                LocalActivityResultRegistryOwner provides picks,
            ) {
                OritherTheme(isSystemInDarkTheme(), dynamic = !intent.getBooleanExtra("calm", false)) {
                    if (guide) {
                        Guide(thing, open = { startActivity(Intent(this, PageActivity::class.java)) }) { guide = false }
                    } else {
                        Root(guide = {
                            thing = it
                            guide = true
                        })
                    }
                    val lot by backend.lot.collectAsState()
                    lot?.let { ShareSheet(it, going = true, files = 0, link = false, computers = null, before = 0, chosen = null, onPick = {}, onCancel = backend::cancel) { backend.lot.value = null } }
                }
            }
        }
    }

    /** Whoever is to pick files or photos has picked these at once. Android's other questions get no answer. */
    private val picks = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
                val names = when (contract) {
                    is ActivityResultContracts.OpenMultipleDocuments -> listOf("Tickets.pdf")
                    is ActivityResultContracts.PickMultipleVisualMedia -> listOf("Harbour.jpg", "Old town.jpg", "Sunset.jpg")
                    else -> return
                }
                window.decorView.post { dispatchResult(requestCode, names.map { Uri.Builder().scheme("stage").path(it).build() }) }
            }
        }
    }

    private companion object {
        const val MEMORY = "stage"
    }
}

/** A computer that takes whatever the trackpad and the keys send. */
internal object Obeys : InputWay {
    override suspend fun ask(method: String, body: JsonObject) = buildJsonObject { put("ready", true) }
    override fun tell(method: String, body: JsonObject) = Unit
}
