package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class MonitorTest {
    @Test
    fun picturesAreCutWholeHoweverTheyArrive() {
        fun unit(type: Int, first: Int, vararg rest: Int, long: Boolean = true) =
            ((if (long) listOf(0) else listOf()) + listOf(0, 0, 1, type, first) + rest.toList()).map { it.toByte() }
        // Settings and a picture in two slices; a picture with its marker; one without.
        val one = unit(0x67, 66, 1) + unit(0x68, 9, 2) + unit(0x65, 0x88, 3, 0, 0, 3, 7) + unit(0x65, 0x40, 4, long = false)
        val two = unit(0x09, 0xF0) + unit(0x41, 0x9A, 5)
        val three = unit(0x41, 0x9B, 6)
        val stream = (one + two + three + unit(0x41, 0x9C, 7)).toByteArray()
        for (step in listOf(1, 3, 7, stream.size)) {
            val got = mutableListOf<List<Byte>>()
            val p = Pictures { b, n -> got += b.take(n) }
            for (from in stream.indices step step) {
                val part = stream.copyOfRange(from, minOf(from + step, stream.size))
                p.add(part, part.size)
            }
            assertEquals("in steps of $step", listOf(one, two, three), got)
        }
    }
}
