package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class MediaScreenLyricsTest {
    @Test
    fun videoTitlesAreCleanedToSongAndArtist() {
        assertEquals("Favorite" to "Isabel LaRosa", LyricsSource.clean("Isabel LaRosa - Favorite (Official Video)", "IsabelLaRosaVEVO"))
        assertEquals("i'm yours" to "Isabel LaRosa", LyricsSource.clean("i'm yours", "Isabel LaRosa - Topic"))
        assertEquals("Song [Live]" to "Band", LyricsSource.clean("Song [Live] [Lyric Video]", "Band"))
    }

    @Test
    fun lrcIsParsedAndSorted() {
        val lines = LyricsSource.parseLrc("[ar: x]\n[00:05.21] Say my name\n[01:02.50][00:10.00]Chorus\n[00:12.00]")
        assertEquals(listOf(5210L, 10000L, 12000L, 62500L), lines.map { it.atMs })
        assertEquals("Chorus", lines[1].text)
        assertEquals("♪", lines[2].text)
    }
}
