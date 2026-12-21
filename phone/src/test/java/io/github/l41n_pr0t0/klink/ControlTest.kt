package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ControlTest {
    @Test
    fun numbersAndLines() {
        assertEquals("1.5", num(1.5f))
        assertEquals("0", num(-0.0001f))
        assertEquals("-0.125", num(-0.125f))
        assertEquals("mouse d move 3.2 -1", mouseMove("d", 3.2f, -1f))
        assertEquals(listOf("type d hi there", "key d enter", "type d two"), typeLines("d", "hi there\ntwo"))
        assertEquals(listOf("key d enter"), typeLines("d", "\n"))
        assertEquals("gamepad d lx=0.5 ly=-1", gamepadLine("d", linkedMapOf("lx" to 0.5f, "ly" to -1f)))
        assertNull(gamepadLine("d", emptyMap()))
    }

    @Test
    fun commandList() {
        val (id, list) = parseCommands(
            """commands dev can-add=true [{"key":"k1","name":"Lock screen","command":"loginctl lock-session"},{"key":"k2","name":"Off","command":"poweroff","biometric":true}]""",
        )!!
        assertEquals("dev", id)
        assertEquals(listOf(RunCommand("k1", "Lock screen", "loginctl lock-session", false), RunCommand("k2", "Off", "poweroff", true)), list)
        assertNull(parseCommands("commandsx dev []"))
    }
}
