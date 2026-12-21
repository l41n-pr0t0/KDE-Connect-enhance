package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class LinesTest {
    @Test
    fun devicesAndPairing() {
        assertEquals(
            Event.DeviceLine(Device("1841f7", true, true, "SM-S928B", 57)),
            parseEvent("""device 1841f7 Paired reachable v8 name="SM-S928B" battery=57 charging=true"""),
        )
        assertEquals(
            Event.DeviceLine(Device("a78b", false, false, "My \"PC\"")),
            parseEvent("""device a78b NotPaired unreachable v8 name="My \"PC\"""""),
        )
        assertEquals(Event.PairRequest("a78b", "AA309E01", "PC"), parseEvent("""pair-request a78b key=AA309E01 name="PC""""))
        assertEquals(Event.PairRequested("a78b", "AA309E01"), parseEvent("pair-requested a78b key=AA309E01"))
        assertEquals(Event.Ping("a78b", "Ping!"), parseEvent("""ping a78b "Ping!""""))
        assertEquals(Event.End, parseEvent("end"))
    }
}
