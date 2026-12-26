package dev.orither.feature.share

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import androidx.core.content.IntentCompat

/** What another app shares: [files], or [text] where there are none. */
internal class Shared(val files: List<Uri>, text: String? = null) {
    val text = text?.takeIf { files.isEmpty() && it.isNotBlank() }
    val isNothing get() = files.isEmpty() && this.text == null
}

/** What [intent] brings, without files of Orither's [own], which only Orither itself could mean. */
internal fun shared(intent: Intent, own: String): Shared {
    val files = IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
        ?: listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
    // Several texts come as a list.
    val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT) ?: intent.getCharSequenceArrayListExtra(Intent.EXTRA_TEXT)?.joinToString("\n")
    return Shared(files.filter { it.scheme == ContentResolver.SCHEME_CONTENT && it.authority?.startsWith(own) == false }, text?.toString())
}

private val WEB_LINK = Regex("""https?://[^\s/?#]+\S*""", RegexOption.IGNORE_CASE)

/** The link that [text] is, if it is one and nothing else: with words around it, the words are meant as well. */
internal fun webLink(text: String): String? = text.trim().takeIf(WEB_LINK::matches)
