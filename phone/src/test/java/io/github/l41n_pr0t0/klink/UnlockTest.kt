package io.github.l41n_pr0t0.klink

import java.io.File
import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UnlockTest {
    @Test
    fun stateIsPerComputer() {
        assertEquals("pc1" to Unlock.State(ready = true, locked = false), parseUnlockState("unlock-state pc1 ready=true locked=false"))
        assertNull(parseUnlockState("unlock-result pc1 unlocked"))
        assertNull(parseUnlockState("unlock-state"))
    }

    /** Spaces, quotes, backslashes and other letters arrive as typed, in one line. */
    @Test
    fun passwordArrivesAsTyped() {
        for (p in listOf(" a b ", "q\"uo\\te", "päß字🙂", "</x>")) {
            val line = unlockLine("pc1", p)
            assertEquals(p, JSONArray("[" + line.removePrefix("unlock pc1 ") + "]").getString(0))
            assertEquals(1, line.lines().size)
        }
    }

    /** The core's results and what the app says for them are the same set. */
    @Test
    fun everyResultHasAText() {
        val rust = File("../desktop/klink/src/unlock.rs").readText().substringAfter("RESULTS: [&str; 8] =").substringBefore("];")
        assertEquals(Regex("\"([a-z-]+)\"").findAll(rust).map { it.groupValues[1] }.toSet(), UNLOCK_RESULTS.keys)
    }
}
