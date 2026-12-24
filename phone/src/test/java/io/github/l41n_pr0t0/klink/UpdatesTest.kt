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
}
