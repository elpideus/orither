package dev.orither.feature.devices

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.core.content.edit
import dev.orither.feature.Feature
import dev.orither.link.Link
import dev.orither.link.Peer
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.updateAndGet
import kotlinx.coroutines.launch
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement

@Serializable
internal enum class Form {
    @SerialName("desktop") DESKTOP,
    @SerialName("laptop") LAPTOP,
    @SerialName("mini") MINI,
    @SerialName("all-in-one") ALL_IN_ONE,
    @SerialName("tablet") TABLET,
    @SerialName("virtual") VIRTUAL,
}

/** The colours a drawing can have, the same as on the computer. */
@Serializable
internal enum class Colour { GRAPHITE, SILVER, SAND, ROSE, VIOLET, BLUE, TEAL, GREEN }

/** What a computer says of itself: `About` in the computer's `features/devices/computer.rs`. */
@Serializable
internal data class Said(val maker: String = "", val model: String = "", val form: Form = Form.DESKTOP, val system: String = "", val distribution: String = "")

/** What the person made of a computer on this phone. What is null is as the computer says. */
@Serializable
internal data class Chosen(
    val name: String? = null,
    val maker: String? = null,
    val model: String? = null,
    val form: Form? = null,
    val colour: Colour? = null,
    /** The name of a picture of their own, in [Computers]. */
    val picture: String? = null,
)

/** What this phone knows of a computer. [said] is null until the computer has said it once. */
@Serializable
internal data class Known(val said: Said? = null, val chosen: Chosen = Chosen())

/** A computer as it is shown. */
internal data class Look(val maker: String, val model: String, val form: Form, val system: String, val distribution: String, val colour: Colour?, val picture: String?)

internal val Known.look: Look
    get() = Look(
        maker = chosen.maker ?: said?.maker.orEmpty(),
        model = chosen.model ?: said?.model.orEmpty(),
        form = chosen.form ?: said?.form ?: Form.DESKTOP,
        system = said?.system.orEmpty(),
        distribution = said?.distribution.orEmpty(),
        colour = chosen.colour,
        picture = chosen.picture,
    )

/** What a computer is, beside the [name] it goes by: only what that name does not say already. */
internal fun Look.besides(name: String): String =
    listOf(maker.takeUnless { model.contains(it, ignoreCase = true) }.orEmpty(), model).filter { it.isNotEmpty() && !name.contains(it, ignoreCase = true) }.joinToString(" ")

/** What of a draft is worth keeping: only what is another thing than the computer, which calls itself [name], says. */
internal fun Chosen.beside(name: String, said: Said?): Chosen {
    fun other(value: String?, own: String?) = value?.trim()?.replace(SPACES, " ")?.take(LONGEST)?.takeIf { it.isNotEmpty() && it != own.orEmpty() }
    return copy(name = other(this.name, name), maker = other(maker, said?.maker), model = other(model, said?.model), form = form.takeUnless { it == (said?.form ?: Form.DESKTOP) })
}

private val SPACES = Regex("\\s+")
internal const val LONGEST = 80

/** A computer newer than this app may say more, or a form that nobody here can draw. */
private val lenient = Json {
    ignoreUnknownKeys = true
    coerceInputValues = true
}

internal fun saidIn(about: JsonElement): Said = lenient.decodeFromJsonElement(about)

/** What each linked computer is, and what the person calls it here. Debug builds have a stand-in. */
internal interface Looks {
    val all: StateFlow<Map<String, Known>>
    fun choose(computer: String, chosen: Chosen)

    /** Keeps a picture that was cropped, and answers its name. It goes again unless it is chosen. */
    fun keep(picture: Bitmap): String

    /** Null for one that is not there or does not open any more. */
    fun picture(name: String): Bitmap?
}

/** They are kept on this phone, and no computer is told what it is called here. */
internal class Computers private constructor(context: Context) : Looks {
    private val memory = context.getSharedPreferences("computers", Context.MODE_PRIVATE)
    private val folder = context.filesDir.resolve("computers")
    private val kept = MutableStateFlow(runCatching { lenient.decodeFromString<Map<String, Known>>(memory.getString(KEPT, null) ?: "{}") }.getOrDefault(emptyMap()))
    private val pictures = LruCache<String, Bitmap>(8)

    override val all: StateFlow<Map<String, Known>> = kept

    /** [peer] under the name it has here. */
    fun named(peer: Peer): Peer = kept.value[peer.id]?.chosen?.name?.let { peer.copy(device = peer.device.copy(name = it)) } ?: peer

    fun heard(computer: String, said: Said) = change { it + (computer to (it[computer] ?: Known()).copy(said = said)) }

    override fun choose(computer: String, chosen: Chosen) {
        change { it + (computer to (it[computer] ?: Known()).copy(chosen = chosen)) }
        tidy()
    }

    fun forget(computer: String) {
        change { it - computer }
        tidy()
    }

    private fun change(how: (Map<String, Known>) -> Map<String, Known>) {
        val now = kept.updateAndGet(how)
        memory.edit { putString(KEPT, Json.encodeToString(now)) }
    }

    override fun keep(picture: Bitmap): String {
        val name = UUID.randomUUID().toString()
        folder.mkdirs()
        val format = if (picture.hasAlpha()) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG
        folder.resolve(name).outputStream().use { picture.compress(format, QUALITY, it) }
        pictures.put(name, picture)
        return name
    }

    override fun picture(name: String): Bitmap? = pictures[name] ?: BitmapFactory.decodeFile(File(folder, name).path)?.also { pictures.put(name, it) }

    private fun tidy() {
        val used = kept.value.values.mapNotNullTo(HashSet()) { it.chosen.picture }
        folder.listFiles()?.filter { it.name !in used }?.forEach(File::delete)
    }

    companion object {
        private const val KEPT = "kept"
        private const val QUALITY = 90

        @Volatile private var only: Computers? = null

        fun of(context: Context): Computers = only ?: synchronized(this) { only ?: Computers(context.applicationContext).also { only = it } }
    }
}

/** Asks each computer what it is, each time it comes: it may have been updated. */
internal class Devices(context: Context) : Feature {
    override val id = "devices"
    private val computers = Computers.of(context)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun connected(peer: Peer) {
        // One from before computers could say has no answer, and is drawn as any computer.
        scope.launch { runCatching { saidIn(Link.call(peer.id, "system", "about")) }.onSuccess { computers.heard(peer.id, it) } }
    }

    override fun unlinked(peer: String) = computers.forget(peer)
}
