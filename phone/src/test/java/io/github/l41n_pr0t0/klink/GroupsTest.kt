package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class GroupsTest {
    /** Order, any characters in a name, empty groups and a device in two groups survive saving. */
    @Test fun savedGroupsComeBack() {
        val groups = listOf(Group("1", "Work \"laptop\" | é", setOf("pc1", "pc2")), Group("2", "Office computers"), Group("3", "Linux", setOf("pc1")))
        assertEquals(groups, Groups.parse(Groups.write(groups)))
        assertEquals(emptyList<Group>(), Groups.parse("[]"))
    }
}
