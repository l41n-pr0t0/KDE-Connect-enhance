package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class UpdatesTest {
    @Test
    fun onlyANewerReleaseIsAnUpdate() {
        fun found(tag: String, installed: String) = Updates.newer("""{"tag_name":"$tag","html_url":"page"}""", installed)
        assertEquals(Update("0.3.0", "page"), found("v0.3.0", "0.2.0"))
        assertEquals(Update("0.10.0", "page"), found("v0.10.0", "0.9.1"))
        assertEquals(Update("1.0.1", "page"), found("v1.0.1", "1.0"))
        assertEquals(null, found("v0.2.0", "0.2.0"))
        assertEquals(null, found("v0.2.0", "0.3.0"))
    }

    @Test
    fun onlyKnitsOwnAppWithAChecksumIsInstalled() {
        fun apk(url: String, digest: String) =
            Updates.newer("""{"tag_name":"v0.3.0","html_url":"page","assets":[{"name":"x.zip","browser_download_url":"z"},{"name":"Knit.apk","browser_download_url":"$url",$digest}]}""", "0.2.0")?.apk
        val own = "https://github.com/l41n-pr0t0/Knit/releases/download/v0.3.0/Knit.apk"
        assertEquals(own, apk(own, """"digest":"sha256:ab""""))
        assertEquals(null, apk(own, """"digest":null"""))
        assertEquals(null, apk("https://example.com/Knit.apk", """"digest":"sha256:ab""""))
    }

    @Test
    fun theChosenFolderHasAReadableName() {
        assertEquals("Pictures/PC", Received.name("primary:Pictures/PC"))
        assertEquals("1234-ABCD", Received.name("1234-ABCD:"))
    }
}
