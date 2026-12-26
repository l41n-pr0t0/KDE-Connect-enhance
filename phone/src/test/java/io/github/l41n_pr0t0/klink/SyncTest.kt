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
        assertEquals(
            listOf(
                ClipItem("k1", "a\nb", null, "<b>a</b>"),
                ClipItem("k2", null, "/c/k2.png"),
                ClipItem("k3", null, null, null, 2_000_000L, true, emptyList()),
                ClipItem("k4", null, null, null, 500L, true, listOf(ClipFile("doc.pdf", 500L))),
            ),
            Clips.parse("""clips [{"key":"k1","at":4,"text":"a\nb","html":"<b>a</b>"},{"key":"k2","at":3,"image":"/c/k2.png"},{"key":"k3","at":2,"size":2000000,"pending":true},{"key":"k4","at":1,"files":[{"name":"doc.pdf","size":500}],"size":500,"pending":true}]"""),
        )
        assertNull(Clips.parse("clips-changed"))
        assertEquals(Event.ClipImage("a78b", "/c/k2.png"), parseEvent("""clip-image a78b "/c/k2.png""""))
    }
}
