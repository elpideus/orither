package dev.orither.feature.calls

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class ContactsToldTest {
    @Test
    fun aSyncOfManyContactsIsToldAFewTimesAndAfterItsEnd() = runTest {
        val changes = MutableSharedFlow<Unit>(extraBufferCapacity = 1000)
        val told = mutableListOf<Long>()
        backgroundScope.launch { changes.tellNowAndThen { told += currentTime } }
        runCurrent()
        // For 7 seconds, ten a second.
        repeat(70) {
            changes.emit(Unit)
            advanceTimeBy(100)
        }
        advanceTimeBy(60_000)
        assertEquals(listOf(1_000L, 6_000L, 11_000L), told)
        changes.emit(Unit)
        advanceTimeBy(1_001)
        assertEquals(4, told.size)
    }
}
