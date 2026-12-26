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

    @Test
    fun failures() {
        assertEquals(Event.PairFailed("a78b", "timed-out"), parseEvent("""pair-failed a78b timed-out "Timed out""""))
        assertEquals(
            Event.FileFailed("a78b", true, "connection-lost", "a \"b\".jpg"),
            parseEvent("""send-failed a78b connection-lost "a \"b\".jpg" "link closed""""),
        )
        assertEquals(Event.FileFailed("a78b", false, "no-space", "c.txt"), parseEvent("""file-failed a78b no-space "c.txt" "full""""))
        assertEquals(Event.ConnectFailed("10.0.0.9:1716"), parseEvent("error connect 10.0.0.9:1716: Connection refused"))
        assertEquals(Event.Other("error no device x"), parseEvent("error no device x"))
    }

    @Test
    fun queuedBatchesAreKept() {
        val queue = """[{"id":1,"device":"a","what":{"file":"/data/user/0/x/cache/outgoing/170/a.jpg"}}]"""
        assertEquals(listOf(true, false, false), listOf("170", "17", "171").map { isQueued(queue, it) })
    }

    @Test
    fun everydayEvents() {
        assertEquals(Event.Clipboard("a78b", "two\nlines"), parseEvent("""clipboard a78b "two\nlines""""))
        assertEquals(
            Event.Clipboard("a78b", "bold", "<b>bold</b>"),
            parseEvent("""clipboard a78b "bold" html="<b>bold</b>""""),
        )
        assertEquals(Event.Me("Pixel 9"), parseEvent("""me 1234 name="Pixel 9""""))
        assertEquals(
            Event.ClipPrefsEvent("a78b", "manual", "send"),
            parseEvent("clip-prefs a78b mode=manual direction=send"),
        )
        assertEquals(Event.FileReceived("a78b", "/dl/Trip/a b.jpg"), parseEvent("""file-received a78b 1 "/dl/Trip/a b.jpg""""))
        assertEquals(Event.SharedUrl("a78b", "https://x.org"), parseEvent("""share-url a78b "https://x.org""""))
        assertEquals(Event.FindMyPhone("a78b"), parseEvent("find-my-phone a78b"))
        assertEquals(
            Event.NotificationReply("a78b", "0|com.app|1", "ok \"sure\""),
            parseEvent("""notification-reply a78b "0|com.app|1" "ok \"sure\"""""),
        )
    }
}
