package io.github.l41n_pr0t0.klink

import org.junit.Assert.assertEquals
import org.junit.Test

class FeaturesTest {
    @Test fun offAndMissingFromTheCore() {
        Features.onLine("""features pc1 off=["clipboard"] missing=["sound","sms"]""")
        assertEquals(setOf("clipboard"), Features.off.value["pc1"])
        assertEquals(setOf("sound", "sms"), Features.missing.value["pc1"])
        // An older core sends no missing list: nothing is hidden.
        Features.onLine("""features pc2 off=[]""")
        assertEquals(emptySet<String>(), Features.off.value["pc2"])
        assertEquals(emptySet<String>(), Features.missing.value["pc2"])
    }
}
