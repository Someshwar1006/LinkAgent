package app.linkagent

import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.background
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
            Machine("My laptop", 82, false, 43, false, 80, "Evening Water by Slow Harbour", true, "My earbuds", listOf(
                Player("Spotify", "Evening Water by Slow Harbour", true, true, 62, false, 214, System.currentTimeMillis() / 1000 - 97),
                Player("YouTube", "How the northern lights work", false, false, 100, true, 754, 231)), vitals = Vitals(63, null, 41, listOf(2480), 18, 7300, 15900, 19_400, "Home", 72, swap = 1200, swapOf = 15900, video = 1400, videoOf = 4096), lights = Lamps(keyboard = true, mode = 16, bright = 75, mouse = 80, dpi = 1600, heat = true, limits = listOf(95, 78, 80), glow = 75,
                signals = listOf(Sign("call", true, 0xFFFFFF), Sign("failed", true, 0xFF0000), Sign("claude", true, 0xFF5000), Sign("message", false, 0x0000FF)),
                keys = (0 until 126).joinToString("") { k -> "%06x".format(if (k in listOf(44, 64, 65, 66)) 0xFF5000 else if (k in 1..12) 0x00D0FF else 0x5A28C8) }), front = "Blender"), "Shut down", way,
        )
        pretend(System.currentTimeMillis() / 1000 - 3, listOf(Report("Claude", "Phone app build", "Compiling, then the tests", "running", 62, at)))
        auto = listOf(Auto("power", "", true), Auto("codes", "", true), Auto("games", "", false))
    }

    private fun view(f: View.() -> Unit = {}) = app.linkagent.View().apply { paired = true; name = "My laptop"; switches = mapOf(More.NOTES to true, More.CALLS to true); steps = listOf(Step.TEXT, Step.SPOT) }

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
        val all = listOf("media" to ::media, "dash" to ::dash, "ride" to ::ride, "film" to ::film, "chat" to ::chat, "cinema" to ::cinema, "update" to ::update, "agents" to ::agents, "bottom" to ::bottom, "guide" to ::guide, "talking" to ::talking, "downloads" to ::downloads, "controls" to ::controls, "hold" to ::hold, "lamps" to ::lamps, "car" to ::car, "kernel" to ::kernel, "now" to ::now, "settings" to ::settings,
            "sound" to ::sound, "pairing" to ::pairing, "question" to ::question, "nothing" to ::nothing, "screen" to ::screen, "desk" to ::desk, "notices" to ::notices, "pad" to ::pad, "link" to ::link, "alarm" to ::alarm, "typing" to ::typing, "wall" to ::wall, "auto" to ::auto, "files" to ::files, "voice" to ::voice, "long" to ::long)
        val only = System.getenv("SCREENS")?.split(',')
        for ((name, draw) in all) if (only == null || name in only) draw()
    }

    private fun media() {
        val pic = BitmapFactory.decodeResource(c.resources, R.drawable.scene_wide).asImageBitmap()
        val wave = List(44) { (20 + 70 * kotlin.math.abs(kotlin.math.sin(it * 0.55)) * (0.5 + 0.5 * kotlin.math.cos(it * 0.21))).toInt() }
        val t = talk()
        t.pretend(listOf(
            Line("1", at, true, "beach.jpg", picture = Picture("a.jpg", 5L)),
            Line("2", at + 5, false, "New voice.ogg", picture = Picture("b.ogg", 5L, secs = 10.1f, wave = wave)),
            Line("3", at + 9, true, "memo.m4a", picture = Picture("c.ogg", 5L, secs = 74f, wave = wave.reversed())),
        ), t.jobs, t.laptop, "", Way.LOCAL)
        shoot("media") { App(t, view(), object : Acts { override fun load(name: String, size: Long): ImageBitmap = pic }) }
    }

    /** The moving picture in the README: single frames, which tools/dev/pictures.sh puts together. Everything in it is made up. */
    private fun film() {
        val t = talk(); val v = view().apply { steps = emptyList() }
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
        shadowOf(c.packageManager).addActivityIfNotPresent(ComponentName(c, ComponentActivity::class.java))
        val made = Robolectric.buildActivity(ComponentActivity::class.java).setup()
        val a = made.get()
        val lines = ArrayList<Line>()
        var then = ""
        fun at(done: Int?) = t.pretend(lines.toList(), listOfNotNull(done?.let { iso.copy(percent = it, done = 61_000_000L * it, left = (100L - it) * 15) }), t.laptop, then, Way.LOCAL)
        at(null)
        a.setContent { App(t, v, none) }
        var n = 0
        val dir = File("build/screens/film").apply { deleteRecursively(); mkdirs() }
        fun run(frames: Int, keep: Boolean = true, each: (Int) -> Unit = {}) = repeat(frames) { i ->
            each(i)
            repeat(3) { Snapshot.sendApplyNotifications(); shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(33)); Thread.sleep(12) }
            if (keep) {
                val w = a.window.decorView
                val b = Bitmap.createBitmap(w.width, w.height, Bitmap.Config.ARGB_8888); w.draw(Canvas(b))
                File(dir, "%03d.png".format(n++)).outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
        fun say(id: String, text: String, answer: String, jobs: List<String> = emptyList(), done: Int? = null) {
            lines += Line(id, this.at, true, text); at(done); run(9)
            lines += Line("$id-a", this.at + 1, false, answer, jobs = jobs); at(done); run(14)
        }
        run(25, keep = false)
        run(5)
        say("1", "plss tunr teh volme up", "The volume is at 60% now.")
        say("2", "downlod ubuntu", "Ubuntu 26.10 is on its way.", listOf("a"), 4)
        run(20) { at(4 + it * 3) }
        say("3", "shut it down when thats done", "Okay. It shuts down once the download is finished.", done = 64)
        then = "Shut down"; at(64)
        v.tab = Tab.CONTROLS; run(28)
        v.tab = Tab.DOWNLOADS; run(24)
        made.pause().stop().destroy()
    }

    private fun chat() { shoot("chat") { App(talk(), view(), none) } }
    /** While somebody talks, before that, and with an answer. */
    private fun voice() {
        class Ear(val say: String, val loud: Float, val end: Boolean) : Hearing(c) {
            override fun start() { words = say; on = !end; level.floatValue = loud; if (end) over(say) }
        }
        shoot("voice1") { VoicePage(talk(), view(), none, Ear("", 0f, false)) }
        shoot("voice2") { VoicePage(talk(), view(), none, Ear("play some lofi on the", 0.9f, false)) }
        shoot("voice3") { VoicePage(talk(), view(), none, Ear("how hot is my laptop", 0f, true)) }
    }
    /** A picture on the laptop's desktop, and what the app makes of it. */
    private fun wall() {
        val b = Bitmap.createBitmap(1280, 720, Bitmap.Config.ARGB_8888)
        val p = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        p.shader = android.graphics.LinearGradient(0f, 0f, 0f, 720f, intArrayOf(0xFF0A4A5C.toInt(), 0xFF2F9C95.toInt(), 0xFFF3C98B.toInt()), null, android.graphics.Shader.TileMode.CLAMP)
        Canvas(b).apply { drawRect(0f, 0f, 1280f, 720f, p); p.shader = null; p.color = 0xFFFFE9C4.toInt(); drawCircle(880f, 300f, 70f, p); p.color = 0xFF083642.toInt(); drawRect(0f, 520f, 1280f, 720f, p) }
        Wall.wear(b)
        shoot("wall") { App(talk(), view(), none) }
        shoot("wall2") { App(talk(), view().also { it.tab = Tab.CONTROLS }, none) }
        Wall.wear(null)
        assertTrue(Ink.accent == VIOLET)
    }

    private fun link() {
        val acts = object : Acts { private var n = 0; override suspend fun ping(): Int { n++; return 14 + n * 7 % 11 } }
        shoot("link") { App(talk(), view().also { it.tab = Tab.LINK }, acts) }
        shoot("blue") { androidx.compose.foundation.layout.Column { for (s in BlueState.entries) BlueCard(none, s) } }
        shoot("link2") { App(talk(Way.OFFLINE), view().also { it.tab = Tab.LINK }, none) }
    }
    private fun alarm() { shoot("alarm") { AlarmPage("Gym", {}, {}) } }
    /** What is left of the chat above a keyboard. */
    private fun typing() {
        RuntimeEnvironment.setQualifiers("w390dp-h500dp-port-xhdpi")
        shoot("typing") { App(talk(), view().also { it.later = true }, none) }
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-port-xhdpi")
    }
    private fun update() {
        for ((n, s, p) in listOf(Triple(1, Update.Stage.READY, 0f), Triple(2, Update.Stage.GETTING, 0.6f), Triple(3, Update.Stage.INSTALLING, 1f), Triple(4, Update.Stage.FAILED, 0f), Triple(5, Update.Stage.DONE, 1f))) {
            Update.pretend(s, p, "The laptop is not near. Try again at home.")
            shoot("update$n") { App(talk(), view().also { it.page = Page.UPDATE }, none) }
        }
        Update.pretend(Update.Stage.READY, 0f)
    }
    private fun agents() {
        val pic = BitmapFactory.decodeResource(c.resources, R.drawable.scene_wide).asImageBitmap()
        val t = talk()
        t.pretend(listOf(
            Line("1", at, true, "ping me when the render is done", from = "Laptop"),
            Line("1-a", at + 1, false, "Okay, I tell you when it is done."),
            Line("2", at + 300, false, "The new start page is ready. This is how it looks now.", from = "Claude", picture = Picture("sent-1.jpg", 5L), ping = true),
            Line("3", at + 400, true, "https://www.instagram.com/reel/abc123/"),
            Line("3-a", at + 401, false, "Got your Instagram reel link.", buttons = listOf(Say("Open on the laptop", "open x"))),
            Line("4", at + 500, false, "Deploy it?", from = "Builder", ask = Question("q", listOf("Yes", "Not today"), at + 1_000_000)),
        ), emptyList(), t.laptop, "", Way.LOCAL)
        shoot("agents") { App(t, view().also { it.later = true; it.copied = true }, object : Acts { override fun load(name: String, size: Long): ImageBitmap = pic }) }
    }
    private fun cinema() {
        val names = listOf("Big.Buck.Bunny.2008.1080p.x264.mkv", "Sintel_4K.mp4", "Holiday in Goa.mp4", "Tears.of.Steel.2012.720p.webm", "Birthday.mov", "Elephants Dream.avi")
        val l = names.mapIndexed { i, n -> Item(n, "/v/$n", size = 300_000_000L * (i + 1), at = at) }
        assertEquals("Big Buck Bunny 2008", title(names[0])); assertEquals("Sintel 4K", title(names[1])); assertEquals("1:01:05", span(3665))
        val s = Store.get(c)
        Watched.put(s, l[2].path, 640, 1800); Watched.put(s, l[1].path, 5, 1800); Watched.put(s, l[0].path, 90, 600)
        assertEquals(listOf(l[0].path, l[2].path), Watched.all(s).map { it.first })
        shoot("cinema") { App(talk(), view().apply { page = Page.CINEMA; films = l }, object : Acts { override fun folder(path: String, then: (Shelf?, String) -> Unit) = then(Shelf("Videos", path, null, l), "") }) }
        s["watched"] = null
    }
    private fun guide() {
        for ((n, p) in listOf("news" to Page.NEWS, "help" to Page.HELP, "settings2" to Page.SETTINGS)) shoot(n) { App(talk(), view().also { it.page = p }, none) }
    }
    private fun bottom() {
        RuntimeEnvironment.setQualifiers("w390dp-h2100dp-port-hdpi")
        shoot("bottom") { App(talk(), view().also { it.tab = Tab.CONTROLS }, none) }
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-port-xhdpi")
        val t = talk(); t.pretend(t.lines, t.jobs.filter { !it.active }, t.laptop, "", Way.LOCAL)
        val now = System.currentTimeMillis() / 1000
        t.pretend(now, emptyList())
        shoot("idle") { App(t, view().also { it.tab = Tab.DOWNLOADS }, none) }
        t.pretend(now, listOf(Report("Shorts Factory", "The man who walked barefoot to the sea", "Recording the voice, line 14 of 32", "running", 43, now), Report("Claude", "Phone app build", "All tests pass", "done", 100, now - 900)))
        shoot("render") { App(t, view().also { it.tab = Tab.DOWNLOADS }, none) }
    }
    private fun downloads() { shoot("downloads") { App(talk(), view().also { it.tab = Tab.DOWNLOADS }, none) } }
    /** Every picture of the laptop's card. */
    private fun now() {
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-port-hdpi")
        val due = java.util.Calendar.getInstance().apply { add(java.util.Calendar.DATE, 1); set(java.util.Calendar.HOUR_OF_DAY, 18); set(java.util.Calendar.MINUTE, 30) }.timeInMillis / 1000
        val all = scenes(talk(), view(), none, Next.of("call mum", due, 7_900, "18:30"), 0)
        assertTrue(all.map { it.key }.toString(), all.last().key == "tip" && all.any { it.key == "next" } && all.none { "\u00b0" in it.text })
        for (m in all.filter { it.key != "front" } + Matter("missed", Pic.BELL, Ink.accent, "3 new notifications there", "Discord: Ravi")) shoot("slide-${m.key}") {
            androidx.compose.foundation.layout.Column(androidx.compose.ui.Modifier.background(Ink.card).padding(20.dp)) { Scenes(listOf(m)) }
        }
        val l = listOf(Pic.ASK to 0f, Pic.HOT to 0.7f, Pic.BATTERY to 0.17f, Pic.DRIVE to 0.95f, Pic.WINDOW to 0f, Pic.WORK to 0f)
        for ((p, n) in l) shoot("now-${p.name.lowercase()}") {
            androidx.compose.foundation.layout.Column(androidx.compose.ui.Modifier.fillMaxSize().background(Ink.card).padding(20.dp)) {
                Scenes(listOf(Matter("a", p, Ink.accent, "Only 8 GB free", "Large files are the quickest way to more room.", n, listOf(Deed("Pause", Draw.PAUSE) {}, Deed("Lights out", Draw.MOON) {})), Matter("b", Pic.CALM, Ink.accent, "All good")))
            }
        }
    }
    private fun kernel() {
        val now = System.currentTimeMillis() / 1000
        val l = KernelLog(listOf(KernelLine(3, now - 60, "usb 1-2: device descriptor read/64, error -71", 4), KernelLine(4, now - 900, "nvme nvme0: using unchecked data buffer", 1),
            KernelLine(6, now - 4000, "wlan0: associated", 1), KernelLine(3, now - 90000, "ACPI BIOS Error (bug): Could not resolve symbol [\\_SB.PCI0], AE_NOT_FOUND", 1)), 2431)
        shoot("kernel") { App(talk(), view().also { it.page = Page.KERNEL }, object : Acts { override fun kernel(all: Boolean, then: (KernelLog?, String) -> Unit) = then(l, "") }) }
    }
    /** The dashboard, in a pretend car. */
    private fun dash() {
        RuntimeEnvironment.setQualifiers("w912dp-h432dp-land-xhdpi")
        val m = Music(c) {}.apply { pretend("Evening Water", "Slow Harbour", Sung(longArrayOf(0), listOf("The river keeps the light", "And carries it along"))) }
        val now = mapOf(Gauge.SPEED to 54f, Gauge.RPM to 1900f, Gauge.COOLANT to 88f, Gauge.LOAD to 42f, Gauge.KPL to 21.4f, Gauge.FLOW to 34f, Gauge.INTAKE to 41f, Gauge.KPL_AVG to 18.6f, Gauge.VOLTS to 14.1f, Gauge.MAF to 22f, Gauge.RAIL to 6100f, Gauge.BOOST to 7.2f)
        fun one(name: String, values: Map<Gauge, Float> = now, at: Long = 100_000, f: DashView.() -> Unit = {}) {
            val a = Robolectric.buildActivity(android.app.Activity::class.java).setup()
            val d = DashView(a.get(), m) { values[it] ?: Float.NaN }
            d.frozen = 100_000; d.settings(); d.f(); d.frozen = at
            val spec = { n: Int -> View.MeasureSpec.makeMeasureSpec(n, View.MeasureSpec.EXACTLY) }
            d.measure(spec(1824), spec(864)); d.layout(0, 0, 1824, 864)
            save(name, d); a.pause().stop().destroy()
        }
        Ride.link = ""
        one("dash")
        one("dash-hole") { hole = 90f }
        one("dash-red", now + mapOf(Gauge.SPEED to 127f, Gauge.RPM to 3400f))
        one("dash-start", at = 100_650) { intro() }
        one("dash-sweep", at = 101_450) { intro() }
        one("dash-music") { side = Side.MUSIC }
        Ride.last = Trip(0).apply { ended = 2_820_000; km = 31.4; litres = 1.69; fuelKm = 31.4; top = 96f; moving = 2_400_000; idle = 420_000; rpm = 3100f; coolant = 92f }
        one("dash-trip") { side = Side.TRIP }
        one("dash-all") { side = Side.ALL }
        Ride.last = null
    }
    private fun ride() {
        RuntimeEnvironment.setQualifiers("w390dp-h4200dp-port-hdpi")
        Trips.keep(c, Trip(at * 1000).apply { ended = started + 2_820_000; km = 31.4; litres = 1.69; fuelKm = 31.4; top = 96f; moving = 2_400_000; idle = 420_000 })
        shoot("ride") { App(talk(), view().also { it.page = Page.RIDE }, none) }
    }
    private fun car() {
        RuntimeEnvironment.setQualifiers("w390dp-h1300dp-port-hdpi")
        val l = listOf(Car("00:00:00:00:00:01", "My car", true), Car("00:00:00:00:00:02", "Family car", true), Car("00:00:00:00:00:03", "Headphones", false))
        Store.get(c)["car"] = "1"
        Drive.choose(c, l[0], true)
        shoot("car") { androidx.compose.foundation.layout.Box(androidx.compose.ui.Modifier.fillMaxSize().background(Ink.back)) { CarPage(view(), none, l) } }
    }
    private fun lamps() {
        RuntimeEnvironment.setQualifiers("w390dp-h2700dp-port-hdpi")
        shoot("lamps") { App(talk(), view().also { it.page = Page.LAMPS }, none) }
    }
    private fun controls() { shoot("controls") { App(talk(), view().also { it.tab = Tab.CONTROLS }, none) } }
    /** Lights out, held down. */
    private fun hold() {
        RuntimeEnvironment.setQualifiers("w390dp-h700dp-port-hdpi")
        shoot("hold") { Column(Modifier.background(Ink.back).padding(16.dp), Arrangement.spacedBy(24.dp)) { Dark(Lamps(), true, 0, none); Dark(Lamps(out = true, total = true), false, 0, none) } }
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-port-xhdpi")
    }
    /** Long pages from top to bottom. */
    private fun long() {
        RuntimeEnvironment.setQualifiers("w390dp-h1700dp-port-hdpi")
        shoot("long1") { App(talk(), view().also { it.tab = Tab.CONTROLS }, none) }
        shoot("long2") { App(talk(), view().also { it.tab = Tab.LINK }, none) }
        shoot("long3") { App(talk(), view().also { it.page = Page.SETTINGS }, none) }
        shoot("long4") { App(talk(), view().also { it.tab = Tab.DOWNLOADS }, none) }
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-port-xhdpi")
    }
    private fun settings() { shoot("settings") { App(talk(), view().also { it.page = Page.SETTINGS }, none) } }
    private fun sound() {
        shoot("sound") { App(talk(), view().also { it.page = Page.SOUND }, none) }
        Share.toPhone = true; shoot("sound2") { App(talk(), view().also { it.page = Page.SOUND }, none) }; Share.toPhone = false
        Share.toLaptop = true; shoot("sound3") { App(talk(), view().also { it.page = Page.SOUND }, none) }; Share.toLaptop = false
    }
    private fun pairing() {
        for (x in Act.entries) shoot("hello-${x.ordinal}") {
            WelcomePage(view().also { it.paired = false; it.name = if (x < Act.JOINED) "" else "My laptop"; it.steps = listOf(Step.AWAKE, Step.NOTES, Step.SPOT, Step.BLUE, Step.TEXT) }, none, x)
        }
        shoot("hello-bad") { WelcomePage(view().also { it.paired = false; it.name = ""; it.pairing = "The laptop did not answer. Check that both are on the same Wi-Fi."; it.pairBad = true }, none, Act.CODE) }
    }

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
            Line("s", at + 12, true, "find the latest pdf on my phone, send it to the laptop and open it"),
            Line("s-a", at + 13, false, "", "working", steps = listOf(Stage("Find the latest PDF on your phone", "done", "Rent contract.pdf"), Stage("Send it to the laptop", "working"), Stage("Open it"))),
            Line("4", at + 20, true, "whats using memory"),
            Line("4-a", at + 21, false, "Looking", "working"),
            Line("5", at + 25, true, "and close it", "sending"),
        ), emptyList(), t.laptop, "", Way.RELAY)
        shoot("talking") { App(t, view(), object : Acts { override fun load(name: String, size: Long): ImageBitmap = pic }) }
    }

    private fun files() {
        fun acts(s: Shelf) = object : Acts { override fun folder(path: String, then: (Shelf?, String) -> Unit) = then(s, "") }
        val now = System.currentTimeMillis() / 1000
        val l = listOf(Item("Series", "/s", true), Item("Wallpapers", "/w", true), Item("ubuntu-26.04-desktop-amd64.iso", "/u", size = 6_100_000_000, at = now - 600), Item("Trip to the mountains.mp4", "/t", size = 812_000_000, at = now - 4000), Item("Slow Harbour - Evening Water.flac", "/m", size = 31_400_000, at = now - 90_000), Item("IMG_2041.jpg", "/i", size = 4_100_000, at = now - 400_000), Item("Rent contract.pdf", "/p", size = 220_000, at = now - 40_000_000))
        Moves.list.clear()
        Moves.list += Move("Trip to the mountains.mp4", 812_000_000, false).apply { done = 517_000_000; state = "goes" }
        shoot("files") { App(talk(), view().apply { page = Page.FILES; folder = "/d" }, acts(Shelf("Downloads", "/d", "/", l))) }
        Moves.list.clear()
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
