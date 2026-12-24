package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ComputerFilesTest {
    @Test fun aFolderOfTheComputer() {
        val f = parseComputerFiles("""files pc1 {"path":"a b","want":"list","more":true,"items":[{"name":"c d","dir":true},{"name":"e.jpg","size":7,"at":9}]}""", "pc1")!!
        assertEquals(ComputerFolder("a b", false, listOf(ComputerFile("c d", true, 0, 0), ComputerFile("e.jpg", false, 7, 9)), true, null), f)
        val refused = parseComputerFiles("""files pc1 {"path":".ssh/id","want":"get","items":[],"more":false,"error":"unreadable"}""", "pc1")!!
        assertEquals(true to "unreadable", refused.get to refused.error)
        assertNull("another computer", parseComputerFiles("""files pc2 {"path":"","items":[]}""", "pc1"))
        assertNull(parseComputerFiles("files pc1 {", "pc1"))
    }
}
