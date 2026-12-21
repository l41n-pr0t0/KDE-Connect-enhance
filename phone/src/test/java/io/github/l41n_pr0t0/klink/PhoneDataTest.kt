package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneDataTest {
    @Test
    fun lines() {
        assertEquals("call ringing +1555 Ann Lee", callLine("ringing", "+1555", "Ann Lee"))
        assertEquals("call idle -", callLine("idle", null, null))
        assertEquals("signal 1 LTE 3 Jio", signalLine(1, networkName(13), 3, "Jio"))
        assertEquals("signal 2 off", signalLine(2, null, 0, "Jio"))
        assertEquals("CDMA2000", networkName(7))
    }
}
