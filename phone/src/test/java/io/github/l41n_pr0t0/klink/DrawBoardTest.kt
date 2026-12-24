package io.github.l41n_pr0t0.klink

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class DrawBoardTest {
    @Test
    fun aPageSaysWhatIsUnderItsInk() = runBlocking {
        val got = mutableListOf<Pair<String, Boolean>>()
        val job = launch(Dispatchers.Unconfined, CoroutineStart.UNDISPATCHED) { Board.background.collect { got += it } }
        Board.onLine("draw-page abc 1 2 white")
        Board.onLine("draw-page abc 2 2 black grid")
        assertEquals(2 to 2, Board.page.value)
        // An older computer sends only the numbers.
        Board.onLine("draw-page abc 1 3")
        assertEquals(1 to 3, Board.page.value)
        assertEquals(listOf("white" to false, "black" to true), got)
        job.cancel()
    }
}
