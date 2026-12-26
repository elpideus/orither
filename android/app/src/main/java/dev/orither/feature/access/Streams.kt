package dev.orither.feature.access

/** How many streams are kept before the ended ones are looked for. */
private const val LOOK_AT = 64

/** The streams computers have open, and what each serves, so that turning a thing off ends them at once. */
internal class Streams<S : Any>(private val isOpen: (S) -> Boolean, private val close: (S) -> Unit) {
    private class Use(val computer: String, val serves: Set<What>)

    private val running = HashMap<S, Use>()

    @Synchronized
    fun add(stream: S, computer: String, serves: Set<What>) {
        if (serves.isEmpty()) return
        if (running.size >= LOOK_AT) running.keys.removeAll { !isOpen(it) }
        running[stream] = Use(computer, serves)
    }

    /** Ends each stream that serves nothing but what is [off] for its computer. */
    @Synchronized
    fun end(off: (computer: String) -> Set<What>) {
        val ended = running.filterValues { off(it.computer).containsAll(it.serves) }.keys.toList()
        ended.forEach {
            running.remove(it)
            close(it)
        }
    }
}
