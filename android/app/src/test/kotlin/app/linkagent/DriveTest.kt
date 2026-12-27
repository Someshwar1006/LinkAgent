package app.linkagent

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DriveTest {
    private fun note(who: String, text: String = "secret") = News(who, text, false)
    private val news = News("Claude", "The build is done.", true)

    @Test fun saysWhoButNeverWhat() {
        assertEquals("Message from Mia.", Lines.opening(listOf(note("Mia")), true))
        assertEquals("Messages from Mia and Tom.", Lines.opening(listOf(note("Mia"), note("Tom")), false))
        assertEquals("Messages from Mia and 2 others.", Lines.opening(listOf(note("Mia"), note("Tom"), note("Ann")), false))
        assertEquals(Lines.OPENING, Lines.opening(listOf(note("Mia"), news), true))
        // No music, no excuse for interrupting it.
        assertNull(Lines.opening(listOf(news), false))
        assertFalse(Lines.opening(listOf(note("Mia")), true)!!.contains("secret"))
    }

    @Test fun readsLikeAPerson() {
        assertEquals("Mia says: On my way. See a link", Lines.full(note("Mia", "On my way \ud83d\ude97\nSee https://example.com/x?y=1")))
        assertEquals("Claude says: The build is done.", Lines.full(news))
        assertEquals("Done, 3 files", Lines.full(News("", "**Done**, `3 files`", true)))
        assertEquals("Mia says: something without words", Lines.full(note("Mia", "\ud83d\ude02\ud83d\ude02")))
        val long = Lines.spoken("word ".repeat(200))
        assertTrue(long.length < 340 && long.endsWith("word, and more."))
        val l = Lines.together(listOf(note("Mia", "Hi"), news, note("Mia", "Call me?")))
        assertEquals(listOf("Hi\nCall me?", "The build is done."), l.map { it.text })
        assertEquals("Mia says: Hi. Call me?", Lines.full(l[0]))
    }

    @Test fun understandsYesAndNo() {
        for (s in listOf("yeah", "Yer", "ok", "yes please", "go on", "read it")) assertEquals(s, true, Lines.yes(s))
        for (s in listOf("no", "not now", "don't read it", "later")) assertEquals(s, false, Lines.yes(s))
        for (s in listOf("", "turn left", "nothing else matters")) assertNull(s, Lines.yes(s))
    }
}
