package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SyncTest {
    @Test
    fun pickedFoldersArePaths() {
        val sd = "/storage/emulated/0"
        assertEquals("$sd/DCIM/Camera", pathOf("primary:DCIM/Camera", sd))
        assertEquals("/storage/1A2B-3C4D/Music", pathOf("1A2B-3C4D:Music", sd))
        assertNull("the whole storage", pathOf("primary:", sd))
        assertNull(pathOf("home:Documents", sd))
        assertNull(pathOf("raw:/data", sd))
    }

    @Test
    fun linesOfTheCore() {
        val f = Sync.parse("""sync-folders [{"id":"f1","name":"My \"notes\"","path":"/x","devices":["pc"],"files":3,"pending":2,"error":null,"mode":"backup"}]""")!!.single()
        assertEquals(SyncFolder("f1", "My \"notes\"", "/x", setOf("pc"), 3, 2, null, "backup"), f)
        assertEquals("no-space", Sync.parse("""sync-folders [{"id":"f1","name":"n","path":"/x","devices":[],"files":0,"pending":0,"error":"no-space"}]""")!!.single().error)
        assertNull(Sync.parse("sync-failed pc no-space"))
        assertEquals(listOf(ClipItem("k1", "a\nb", null, "<b>a</b>"), ClipItem("k2", null, "/c/k2.png")),
            Clips.parse("""clips [{"key":"k1","at":2,"text":"a\nb","html":"<b>a</b>"},{"key":"k2","at":1,"image":"/c/k2.png"}]"""))
        assertNull(Clips.parse("clips-changed"))
        assertEquals(Event.ClipImage("a78b", "/c/k2.png"), parseEvent("""clip-image a78b "/c/k2.png""""))
    }
}
