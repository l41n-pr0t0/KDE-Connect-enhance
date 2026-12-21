package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class MediaScreenTest {
    @Test
    fun playerAndSinkLines() {
        val p = parsePlayer("""dev "VLC media player" playing=true title="Song \"x\"" artist="A B" album="" pos=1000 length=5000 volume=80 loop="None" shuffle=false art="file:///a.png"""", now = 100)!!
        assertEquals("VLC media player", p.name)
        assertEquals("Song \"x\"", p.title)
        assertEquals("A B", p.artist)
        assertEquals(1500L, p.positionNow(600))
        assertEquals(5000L, p.positionNow(99_000))
        assertEquals("file:///a.png", p.artUrl)
        val s = parseSink("""dev "alsa_output.x" volume=40 max=100 muted=false default=true description="Speakers"""")!!
        assertEquals(Sink("alsa_output.x", 40, 100, false, true, "Speakers"), s)
        assertEquals(mapOf("usb" to "true", "mirroring" to "false", "error" to "a b"), fields("""dev usb=true mirroring=false error="a b""""))
        assertEquals("1:05", clock(65_000))
    }
}
