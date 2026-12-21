package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class NotifyLineTest {
    @Test
    fun oneLineWithFields() {
        assertEquals(
            "notify 0|com.chat|7 Chat | Ana | hi / there two lines | Mark read | reply",
            notifyLine(wireKey("0|com.chat|7"), "Chat", "Ana", "hi | there\ntwo lines", listOf("Mark read"), true),
        )
        // No field is left empty.
        assertEquals("notify k App | App | App", notifyLine("k", "App", "", "", emptyList(), false))
        assertEquals("a_b", wireKey("a b"))
    }
}
