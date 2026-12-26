package dev.orither.link

import kotlin.coroutines.AbstractCoroutineContextElement
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob

/**
 * One connection of a computer, with what a call or a stream that came on it runs. [job] ends with
 * it, and so does whatever is a part of that: a computer that connects anew has a new one.
 */
internal class Connection : AbstractCoroutineContextElement(Connection) {
    val job: Job = SupervisorJob()

    companion object : CoroutineContext.Key<Connection> {
        /** The one that what runs now came on. */
        suspend fun job(): Job = checkNotNull(coroutineContext[this]) { "not asked for by a computer" }.job
    }
}
