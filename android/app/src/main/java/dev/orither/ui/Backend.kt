package dev.orither.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.orither.feature.access.Item
import dev.orither.feature.access.Use
import dev.orither.feature.access.What
import dev.orither.feature.hardware.Stop
import dev.orither.feature.share.Sent
import dev.orither.link.Peer
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow

/** What the phone can do for a computer, now. */
internal enum class Tool { TRACKPAD, SECOND_SCREEN, SCREENS, FILES, CLIPBOARD }

/** What a look at the way to a computer found. Each of these is something the phone or the link knows for certain. */
internal enum class Finding {
    FINE,

    /** It answers, over a server on the way. */
    INDIRECT,

    /** So it is, although both are on the same network. */
    KEPT_APART,
    NO_NETWORK,

    /** The Wi-Fi wants the person to sign in on a page of its own first. */
    SIGN_IN,
    NO_INTERNET,

    /** The internet is there, and none of Orither's servers. */
    NO_SERVERS,

    /** It answers, and the two versions cannot talk: this phone's is the older one, the computer's, or nobody knows. */
    OLD_HERE,
    OLD_THERE,
    VERSIONS,

    /** This phone is online, and the computer does not answer. */
    NO_ANSWER,
    NOT_KNOWN,
}

/**
 * The part of Orither that only debugging can start, and whether the phone starts it by itself,
 * with no computer. Most of what it does has another way now, so this is for the Advanced page.
 */
internal data class Alone(
    val supported: Boolean = false,
    /** Set up once: from then on the phone starts it. */
    val ready: Boolean = false,
    /** It was set up here, and cannot start before the person turns Developer options on again. */
    val lacksDeveloper: Boolean = false,
    /** Someone starts it again by itself: the phone, or a computer when it next connects. */
    val comesBack: Boolean = false,
    /** The setup waits for the pairing code. */
    val waiting: Boolean = false,
    val working: Boolean = false,
    /** It runs now, however it was started. */
    val running: Boolean = false,
    /** Why it stopped, or what went wrong in the setup, in words. */
    @param:StringRes val problem: Int? = null,
    /** Android's limit on how long a computer stays allowed is held off, or is about to be. */
    val limitOff: Boolean = false,
)

/**
 * What the screens show and do, and all they know of the rest of the app: [RealBackend] is the
 * app itself, and debug builds have a stand-in that can show every state.
 */
internal interface Backend {
    /** False while nobody knows yet whether there are any [computers]. */
    val ready: StateFlow<Boolean>
    val computers: StateFlow<List<Peer>>

    /** True in the first moments after a start, while a computer that is not there yet may only be on its way. */
    val connecting: StateFlow<Boolean>

    /** What this phone's USB port is connected to. */
    val plug: Flow<Plug>
    fun unlink(computer: String)

    /** Looks at the way to [computer]. */
    suspend fun diagnose(computer: String): Finding

    /** Reaches for computers that are away now, instead of at the next try. */
    fun hurry()

    val access: StateFlow<List<Item>>

    /** Reads [access] again, after something that Android does not tell of. */
    fun lookAgain()

    /** The person is back from the page for [need], or says that they did it. */
    fun returned(need: String)

    /** Has Android ask whether the helper may start on the Wi-Fi the phone is on. */
    fun allowHere()

    /** True from the person's tap to allow the Wi-Fi they are on until it is known what they answered Android. */
    val checkingNetwork: StateFlow<Boolean>

    /** What Orither itself still needs to do its work well, which no computer uses: its notices, and Bluetooth. */
    val ownNeeds: List<String>

    /** Whether Android has refused Orither a switch once: only then does it offer to allow them. */
    val refusedOnce: Boolean

    /** Whether accessibility is on in the phone's settings. Some phones leave it on there after they stopped the service. */
    val accessibilityOn: Boolean

    /** The person's own switch for a thing, the same for every computer. */
    fun allow(what: What, on: Boolean)

    /** The computers the person keeps the clipboard from, which is theirs to choose for each. */
    val clipboardKeptFrom: StateFlow<Set<String>>
    fun shareClipboard(computer: String, on: Boolean)

    /** The pages where [need] is turned on, best first. This phone may lack some. */
    fun pages(need: String): List<Intent>

    /** What this phone can do for each computer, by its id, as far as the computer can take it. It said so last, now or another day. */
    val offers: StateFlow<Map<String, Set<Tool>>>
    fun open(context: Context, tool: Tool, computer: String)

    /** What computers use now, as it really runs. */
    val uses: StateFlow<List<Use>>
    fun stop(use: Use)

    /** What the person stopped and has not allowed again: until then that computer does not get it back. */
    val stopped: StateFlow<Set<Stop>>
    fun allowAgain(stop: Stop)

    /** What was sent last from this phone, the newest first. */
    val sent: StateFlow<List<Sent>>
    fun forgetSent()

    /** What waits for its computer as [later], or of that the one file [copy], is not to be sent after all. */
    fun unsend(later: String, copy: String?)

    /** Sends [files], and shows how far they are. For a computer that is away they wait. */
    fun send(context: Context, files: List<Uri>, computer: String)

    /** Sends what was copied last, which only an app in front may read, or keeps it until the computer is back. What came of it, in words with the computer's name. */
    @StringRes
    fun sendClipboard(computer: String): Int

    val alone: StateFlow<Alone>

    /** Begins the setup on the phone's own pages. */
    fun setUpAlone(context: Context)
    fun startAlone()
    fun keepLimit()
}

/** [Backend.ownNeeds], read again whenever the person is back: they change only on the phone's own pages. */
@Composable
internal fun ownNeeds(): List<String> {
    val backend = LocalBackend.current
    var needs by remember(backend) { mutableStateOf(backend.ownNeeds) }
    LifecycleResumeEffect(backend) {
        needs = backend.ownNeeds
        onPauseOrDispose {}
    }
    return needs
}

internal val LocalBackend = staticCompositionLocalOf<Backend> { error("no backend") }
