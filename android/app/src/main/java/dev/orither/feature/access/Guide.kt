package dev.orither.feature.access

import android.content.Context
import dev.orither.R
import dev.orither.feature.Shown
import dev.orither.feature.bringForward
import dev.orither.ui.Thing
import dev.orither.ui.guide.GuideActivity

private const val NOTIFICATION = 10

/** Brings the phone's own guide up for something a computer asks for. */
object Guide {
    /**
     * Shows what [what] still needs on the phone: at once when Orither may come forward, else as a
     * notification that opens it.
     */
    internal fun ask(context: Context, what: What): Shown {
        val thing = checkNotNull(Thing.of(what.id)) { "nothing on the phone's screens is ${what.id}" }
        return bringForward(
            context,
            GuideActivity.intent(context, what.id),
            NOTIFICATION,
            context.getString(R.string.asked_title, context.getString(thing.title)),
            context.getString(R.string.asked_text),
        )
    }
}
