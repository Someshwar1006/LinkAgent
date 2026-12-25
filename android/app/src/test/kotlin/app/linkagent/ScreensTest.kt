package app.linkagent

import android.content.ComponentName
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowChoreographer
import java.io.File
import java.time.Duration

/** Draws the screens on the computer, into build/screens. Fails if one of them crashes or stays empty. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w390dp-h844dp-xhdpi", application = android.app.Application::class)
class ScreensTest {
    private val c get() = RuntimeEnvironment.getApplication()
    private val at = System.currentTimeMillis() / 1000 / 86400 * 86400 + 41_940
    private val iso = Job("a", "ubuntu-26.10.iso", "Your phone", percent = 64, done = 3_900_000_000, total = 6_100_000_000, speed = 4_200_000, left = 540, canPause = true, canCancel = true)

    private fun talk(way: Way = Way.LOCAL) = Talk.get(c).apply {
        pretend(
            listOf(
                Line("1", at, true, "hows my downlod going"),
                Line("1-a", at + 1, false, "Ubuntu 26.10 is 64% done. It should finish in about 9 minutes.", jobs = listOf("a")),
                Line("2", at + 60, true, "shut it down when thats done"),
                Line("2-a", at + 61, false, "Okay. It shuts down once the download is finished.", buttons = listOf(Say("Undo", "keep it on"))),
            ),
            listOf(iso, Job("b", "holiday-photos.zip", "Chrome", percent = 32, total = 212_000_000, done = 68_000_000, left = 180),
                Job("c", "Copying videos to the USB drive", "Files", percent = 88, left = 40), Job("d", "backup.tar.gz", "LinkAgent", phase = "done", total = 18_000_000)),
            Machine("My laptop", 82, false, 43, false, 80, "Evening Water by Slow Harbour", true, "My earbuds", listOf("Focus mode", "Good night", "Movie mode"), listOf(
                Player("Spotify", "Evening Water by Slow Harbour", true, true, 62, false, 214, System.currentTimeMillis() / 1000 - 97),
                Player("YouTube", "How the northern lights work", false, false, 100, true, 754, 231))), "Shut down", way,
        )
    }

    private fun view(f: View.() -> Unit = {}) = app.linkagent.View().apply { paired = true; name = "My laptop"; switches = mapOf(More.NOTES to true, More.CALLS to true) }

    private fun shoot(name: String, content: @Composable () -> Unit): Bitmap {
        // Frames only as time goes by. Otherwise an endless animation keeps the computer busy forever.
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
        shadowOf(c.packageManager).addActivityIfNotPresent(ComponentName(c, ComponentActivity::class.java))
        val made = Robolectric.buildActivity(ComponentActivity::class.java).setup()
        val a = made.get()
        a.setContent(content = content)
        // Pictures are drawn on other threads, so real time has to pass as well.
        repeat(40) { Snapshot.sendApplyNotifications(); shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(40)); Thread.sleep(40) }
        val v = a.window.decorView
        // Closed afterwards: a page that goes on living would change the example of the next one.
        return save(name, v).also { made.pause().stop().destroy() }
    }

    private fun save(name: String, v: View): Bitmap {
        val b = Bitmap.createBitmap(v.width, v.height, Bitmap.Config.ARGB_8888)
        v.draw(Canvas(b))
        File("build/screens").mkdirs()
        File("build/screens/$name.png").outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
        val all = IntArray(b.width * b.height).also { b.getPixels(it, 0, b.width, 0, 0, b.width, b.height) }
        assertTrue("$name is empty", all.toSet().size > 20)
        return b
    }

    private val none = object : Acts {}

    /** One after the other in one test: Compose keeps the main thread of the first test
     * that uses it, and what is drawn later never shows in another. So this has to be the only one with Compose. */
    @Test fun screens() {
        val all = listOf("chat" to ::chat, "talking" to ::talking, "downloads" to ::downloads, "controls" to ::controls, "settings" to ::settings,
            "sound" to ::sound, "pairing" to ::pairing, "question" to ::question, "nothing" to ::nothing, "screen" to ::screen, "desk" to ::desk, "notices" to ::notices, "pad" to ::pad, "auto" to ::auto)
        val only = System.getenv("SCREENS")?.split(',')
        for ((name, draw) in all) if (only == null || name in only) draw()
    }

    private fun chat() { shoot("chat") { App(talk(), view(), none) } }
    private fun downloads() { shoot("downloads") { App(talk(), view().also { it.tab = Tab.DOWNLOADS }, none) } }
    private fun controls() { shoot("controls") { App(talk(), view().also { it.tab = Tab.CONTROLS }, none) } }
    private fun settings() { shoot("settings") { App(talk(), view().also { it.page = Page.SETTINGS }, none) } }
    private fun sound() { Share.toLaptop = true; shoot("sound") { App(talk(), view().also { it.page = Page.SOUND }, none) }; Share.toLaptop = false }
    private fun pairing() { shoot("pairing") { App(talk(), view().also { it.paired = false }, none) } }

    private fun question() {
        shoot("question") {
            App(talk(), view().also { it.asks.add(Ask("Save this file from the laptop?", "holiday-photos.zip, 21 MB", listOf("Save" to {}, "No, thanks" to {}), no = null)) }, none)
        }
    }

    private fun talking() {
        val pic = BitmapFactory.decodeResource(c.resources, R.drawable.scene_wide).asImageBitmap()
        val t = talk(Way.RELAY)
        t.pretend(listOf(
            Line("1", at, true, "send the beach photos to my phone"),
            Line("1-a", at + 1, false, "I found 12 photos in Pictures, Beach. Send them all?", ask = Question("q", listOf("Send them"), at + 1_000_000)),
            Line("2", at + 5, true, "open notes", from = "Laptop"),
            Line("2-a", at + 6, false, "There is no app called notes.", "failed", buttons = listOf(Say("Open Kate", "open kate"), Say("Open Obsidian", "open obsidian"))),
            Line("3", at + 9, true, "show my screen"),
            Line("3-a", at + 10, false, "Here is your screen.", picture = Picture("x.jpg", 5L)),
            Line("4", at + 20, true, "whats using memory"),
            Line("4-a", at + 21, false, "Looking", "working"),
            Line("5", at + 25, true, "and close it", "sending"),
        ), emptyList(), t.laptop, "", Way.RELAY)
        shoot("talking") { App(t, view(), object : Acts { override fun load(name: String, size: Long): ImageBitmap = pic }) }
    }

    private fun auto() {
        val l = listOf(Auto("power", "In a power cut: dim the screen, tell how long the battery lasts, and sleep before it is empty", true), Auto("codes", "Copy one-time codes from the phone to this laptop", true), Auto("games", "Keep notifications quiet while a game runs", false))
        shoot("auto") { App(talk().apply { auto = l }, view().apply { page = Page.AUTO }, object : Acts {}) }
    }

    private fun pad() {
        val acts = object : Acts { override fun remote(picture: Boolean) = Remote(null, picture).pretend(listOf("Laptop", "Monitor"), 1920, 1080) }
        shoot("pad") { App(talk(), view().apply { page = Page.PAD }, acts) }
        RuntimeEnvironment.setQualifiers("w844dp-h390dp-land-xhdpi")
        shoot("live") { App(talk(), view().apply { page = Page.LIVE }, acts) }
    }

    private fun notices() {
        val t = talk()
        val now = System.currentTimeMillis() / 1000
        t.pretend(listOf(
            Notice(3, 3, now - 120, "Firefox", "Download finished", "ubuntu-26.04-desktop-amd64.iso is in your Downloads folder."),
            Notice(2, 2, now - 2400, "Steam", "Update finished", "Hades II is ready to play."),
            Notice(1, 1, now - 9000, "Discover", "14 updates are available", ""),
        ))
        shoot("notices") { App(t, view().apply { page = Page.NOTICES }, none) }
        shoot("chat") { App(t.also { it.pretend(it.notices) }, view(), none) }
    }

    private fun nothing() { val t = talk(Way.OFFLINE); t.pretend(emptyList(), emptyList(), Machine("My laptop"), "", Way.OFFLINE); shoot("nothing") { App(t, view(), none) } }

    private fun screen() {
        RuntimeEnvironment.setQualifiers("w844dp-h390dp-land-xhdpi")
        val pic = BitmapFactory.decodeResource(c.resources, R.drawable.scene_wide).asImageBitmap()
        shoot("screen") { App(talk(), view().also { it.page = Page.SCREEN }, object : Acts { override fun look() = Shot(pic, listOf(Area("Monitor", 0.5f, 0f, 0.5f, 1f), Area("Laptop", 0f, 0f, 0.5f, 1f))) }) }
    }

    private fun desk() { RuntimeEnvironment.setQualifiers("w844dp-h390dp-land-xhdpi"); shoot("desk") { Desk(talk(), { at * 1000 }, "Call home at 9:00", 64 to true, {}, 20.2f) } }

    @Test fun home() {
        val f = FrameLayout(c)
        f.addView(Widget.views(c, talk()).apply(c, f))
        f.measure(View.MeasureSpec.makeMeasureSpec(700, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(320, View.MeasureSpec.EXACTLY))
        f.layout(0, 0, 700, 320)
        save("home", f)
    }

    @Test fun note() {
        val n = Progress.note(c, talk())!!
        val f = FrameLayout(c).apply { setBackgroundColor(-1) }
        f.addView(n.bigContentView.apply(c, f))
        f.measure(View.MeasureSpec.makeMeasureSpec(700, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(300, View.MeasureSpec.EXACTLY))
        f.layout(0, 0, 700, 300)
        save("note", f)
        assertEquals("Pause", n.actions[0].title)
        assertEquals("Keep it on", n.actions[1].title)
    }

    /** The laptop has the same line in its tests. */
    @Test fun pictures() {
        val b = byteArrayOf(0xfb.toByte(), 0xef.toByte(), 0xbe.toByte(), -1, -1, -1, 1)
        assertEquals("----____AQ", Packed.pack(b))
        assertEquals(b.toList(), Packed.unpack("----____AQ").toList())
    }

    @Test fun codes() {
        fun code(s: String) = AlarmListener.code(s)
        assertEquals("482913", code("Your verification code is 482913. Do not share it."))
        assertEquals("482913", code("G-482913 is your Google verification code"))
        assertEquals("123456", code("OTP 123 456 for your card"))
        assertEquals("4821", code("Use 4821 as your one-time passcode"))
        assertEquals(null, code("Dinner at 1930? Table 4821"))
        assertEquals(null, code("Your code word is banana"))
        assertEquals("773201", code("773201 is the OTP for a payment of Rs 1,250.00 on card 98."))
    }
}
