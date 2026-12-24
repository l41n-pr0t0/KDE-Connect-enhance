package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PhotosTest {
    @Test fun whatAComputerAsks() {
        val (device, ask) = parseWant("""photos-want pc1 {"want":"page","at":170,"id":12}""")!!
        assertEquals(listOf<Any>("pc1", "page", 170L, 12L), listOf(device, ask.getString("want"), ask.getLong("at"), ask.getLong("id")))
        assertNull(parseWant("photos-changed pc1"))
        assertNull(parseWant("photos-want pc1 {"))
    }
}
