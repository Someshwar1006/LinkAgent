package app.linkagent

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SlideTest {
    /** The finger went from 80 to 40. The laptop still says 80, then 60 on the way, then 40. */
    @Test
    fun waitsForTheLaptop() {
        assertFalse(agrees(40f, 80)); assertFalse(agrees(40f, 60))
        assertTrue(agrees(40.4f, 40)); assertTrue(agrees(40f, 39))
        // The light of the screen never goes below 5.
        assertTrue(agrees(1f, 5)); assertFalse(agrees(1f, 30))
        assertTrue("a song goes on meanwhile", agrees(100f, 103, 4))
    }

    @Test
    fun everyVersionIsTold() {
        assertTrue(RELEASES.last().version == "0.2" && RELEASES.map { it.version }.toSet().size == RELEASES.size)
        assertTrue(java.io.File("build.gradle.kts").readText().contains("versionName = \"${RELEASES[0].version}\""))
    }
}
