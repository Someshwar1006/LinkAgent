package app.linkagent

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream

@RunWith(RobolectricTestRunner::class)
class FilmTest {
    private val data = ByteArray(5_000_000) { (it * 31 % 253).toByte() }
    private val asked = ArrayList<Long>()

    /** [most] bytes come before the connection breaks. */
    private fun film(most: Int = Int.MAX_VALUE) = Film(data.size.toLong()) { at, _ ->
        asked += at
        ByteArrayInputStream(data, at.toInt(), minOf(most, data.size - at.toInt())) as InputStream
    }

    private fun Film.all(from: Int, n: Int): ByteArray {
        val b = ByteArray(n)
        var have = 0
        while (have < n) { val k = readAt(from.toLong() + have, b, have, n - have); if (k < 0) break; have += k }
        return b.copyOf(have)
    }

    @Test fun readsAnywhere() {
        val f = film()
        assertArrayEquals(data, f.all(0, data.size))
        assertEquals(listOf(0L), asked)
        for (at in listOf(4_900_000, 10, 2_345_678, 2_000_000)) assertArrayEquals(data.copyOfRange(at, at + 90_000), f.all(at, 90_000))
        assertEquals(-1, f.readAt(data.size.toLong(), ByteArray(4), 0, 4))
        assertEquals(1, f.all(data.size - 1, 10).size)
        assertEquals("read before, so nothing was asked again", 1, asked.size)
    }

    @Test fun jumpsBeginAnew() {
        val f = film()
        f.all(0, 1000); f.all(4_800_000, 1000); f.all(0, 1000)
        assertEquals(listOf(0L, 18 * Film.PIECE), asked)
    }

    @Test fun goesOnAfterABreak() {
        assertArrayEquals(data, film(700_000).all(0, data.size))
    }

    @Test fun saysWhatIsWrong() {
        val f = Film(100) { _, end -> end("That is no longer there."); ByteArrayInputStream(ByteArray(0)) }
        assertThrows(IOException::class.java) { f.readAt(0, ByteArray(10), 0, 10) }
        assertEquals("That is no longer there.", f.why)
        f.close()
    }
}
