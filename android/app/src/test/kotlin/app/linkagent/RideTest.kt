package app.linkagent

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.InputStream
import java.io.OutputStream

/** The sums behind the car dashboard. */
@org.junit.runner.RunWith(org.robolectric.RobolectricTestRunner::class)
class RideTest {
    /** A pretend adapter with a pretend car behind it. */
    private class Box(val answers: Map<String, String>) {
        val asked = ArrayList<String>()
        private var out = ArrayDeque<Int>()
        val from = object : InputStream() { override fun available() = out.size; override fun read() = out.removeFirstOrNull() ?: -1 }
        val to = object : OutputStream() {
            val s = StringBuilder()
            override fun write(b: Int) { if (b != 13) { s.append(b.toChar()); return }; val q = s.toString(); s.clear(); asked += q; (answers[q] ?: if (q.startsWith("AT")) "OK" else "NO DATA").plus("\r\r>").forEach { out.add(it.code) } }
        }
    }

    @Test fun readsTheCar() {
        // 04 05 0B 0C 0D 0F 10 11, then 21-40 with 23, and 41-60 with 42.
        val b = Box(mapOf("0100" to "SEARCHING...\r4100183B8001", "0120" to "412020000001", "0140" to "414040000000", "010C" to "410C1AF8", "010C1" to "410C1AF8", "010D1" to "410D36", "01051" to "41057B", "01101" to "41100898", "ATRV" to "14.1V"))
        val e = Elm(b.from, b.to, nap = {})
        assertTrue(e.begin())
        assertEquals(setOf(4, 5, 0x0B, 0x0C, 0x0D, 0x0F, 0x10, 0x11, 0x20, 0x23, 0x40, 0x42), e.has)
        assertEquals(1726f, e.read(Gauge.RPM))
        assertEquals(54f, e.read(Gauge.SPEED))
        assertEquals(83f, e.read(Gauge.COOLANT))
        assertEquals(22f, e.read(Gauge.MAF))
        assertNull(e.read(Gauge.LOAD))
        assertEquals(14.1f, e.volts())
        assertTrue(Fuel.diesel(e.has, null))
        assertEquals(Fuel.Way.DIESEL, Fuel.way(e.has, true))
        assertTrue(!Elm(Box(emptyMap()).let { it.from }, Box(emptyMap()).to, now = object : () -> Long { var t = 0L; override fun invoke(): Long { t += 500; return t } }, nap = {}).begin())
        assertNull(Pid.bytes("NO DATA", 0x0C)); assertNull(Pid.bytes("41 0", 0x0C)); assertNull(Pid.value(0x0C, intArrayOf(1)))
        assertEquals(1726f, Pid.value(0x0C, Pid.bytes("41 0C 1A F8", 0x0C)!!))
    }

    @Test fun knowsTheFuel() {
        fun v(vararg p: Pair<Gauge, Float>): (Gauge) -> Float = { g -> p.toMap()[g] ?: Float.NaN }
        // 14.7 g of air a second burn 1 g of petrol: 3600 g an hour.
        assertEquals(3600 / 745.0, Fuel.rate(Fuel.Way.AIR, false, v(Gauge.RPM to 2000f, Gauge.MAF to 14.7f))!!, 1e-4)
        assertEquals(3600 / 745.0 / 1.1, Fuel.rate(Fuel.Way.LAMBDA, false, v(Gauge.RPM to 2000f, Gauge.MAF to 14.7f, Gauge.LAMBDA to 1.1f))!!, 1e-4)
        assertEquals(22 * 0.4 / (14.5 * 1.3) * 3600 / 832, Fuel.rate(Fuel.Way.DIESEL, true, v(Gauge.RPM to 1700f, Gauge.MAF to 22f, Gauge.LOAD to 40f))!!, 1e-4)
        assertEquals(3.2, Fuel.rate(Fuel.Way.RATE, true, v(Gauge.RPM to 1700f, Gauge.RATE to 3.2f))!!, 1e-4)
        assertEquals(0.0, Fuel.rate(Fuel.Way.DIESEL, true, v(Gauge.RPM to 0f))!!, 0.0)
        // Not known is not nothing.
        assertNull(Fuel.rate(Fuel.Way.DIESEL, true, v(Gauge.RPM to 1700f, Gauge.MAF to 22f)))
        // 1.4 l idling at 800 rpm breathes about 4 g a second from 50 kPa.
        assertEquals(0.97, Fuel.rate(Fuel.Way.DENSITY, false, v(Gauge.RPM to 800f, Gauge.MAP to 35f, Gauge.INTAKE to 30f), 1.4)!!, 0.15)
    }

    @Test fun addsUpTheTrip() {
        val t = Trip(0)
        // An hour at 60 with 3 litres an hour, twice a second.
        for (i in 0..7200) t.add(i * 500L + 1, 60f, 3.0, 1800f, 88f)
        assertEquals(60.0, t.km, 0.01); assertEquals(3.0, t.litres, 0.001); assertEquals(20.0, t.kpl, 0.01); assertEquals(60.0, t.average, 0.02); assertEquals(60f, t.top)
        // The adapter is gone for a while: the way counts, the mileage stays honest.
        for (i in 7201..7920) t.add(i * 500L + 1, 60f, Double.NaN, Float.NaN, Float.NaN)
        assertEquals(66.0, t.km, 0.01); assertEquals(20.0, t.kpl, 0.01)
        // Ten minutes without anything are not made up.
        t.add(t.ended + 600_000, 60f, 3.0, 1800f, 88f)
        assertEquals(66.0, t.km, 0.01)
        // One wrong reading is no top speed.
        t.add(t.ended + 500, 250f, 3.0, 1800f, 88f); t.add(t.ended + 500, 60f, 3.0, 1800f, 88f)
        assertEquals(60f, t.top)
        val u = Trip.from(org.json.JSONObject(t.json().toString()))
        assertEquals(t.km, u.km, 1e-9); assertEquals(t.litres, u.litres, 1e-9); assertEquals(t.moving, u.moving)
        // Going up evenly to 100 in 10 s: 138.9 m.
        val a = Trip(0); for (i in 0..20) a.add(i * 500L + 1, i * 5f, Double.NaN, 2000f, Float.NaN)
        assertEquals(0.1389, a.km, 0.0002)
    }

    @Test fun learnsFromGpsAndThePump() {
        val p = Pace()
        for (i in 0..3000) p.speed(100f, 95f)
        assertEquals(0.95, p.factor, 0.001)
        assertEquals(76f, p.speed(80f, Float.NaN), 0.1f)
        assertEquals(0f, p.speed(0f, 3f)); assertEquals(50f, p.speed(52f, 50f))
        assertTrue(p.speed(Float.NaN, Float.NaN).isNaN())
        // Counted 30 l on 600 km, the pump says 33.
        assertEquals(1.1, Tank.fix(33.0, 30.0, 600.0, 600.0, 1.0)!!, 1e-6)
        // 100 of 600 km were driven without the phone.
        assertEquals(1.1, Tank.fix(33.0, 25.0, 500.0, 600.0, 1.0)!!, 1e-6)
        assertNull(Tank.fix(33.0, 10.0, 200.0, 600.0, 1.0)); assertNull(Tank.fix(33.0, 1.0, 20.0, null, 1.0))
        assertEquals(38.5 to 612.0, filled("38,5 l and 612 km")); assertNull(filled("full"))
    }

    @Test fun measuresTheSprint() {
        val s = Sprint()
        for (i in 0..60) s.add(1000 + i * 500L, minOf(140f, maxOf(0f, (i - 4) * 5f)))
        assertEquals(10f, s.hundred, 0.6f)
        assertEquals(17.35f, s.quarter, 0.2f)
    }

    @Test fun hearsOneAndTwoPresses() {
        val waits = ArrayList<() -> Unit>()
        val did = ArrayList<String>()
        val p = Presses({ _, f -> waits += f }, { did += "song $it" }, { did += "page $it" })
        fun rest() { val l = waits.toList(); waits.clear(); l.forEach { it() } }
        p.press(1); rest(); p.press(1); p.press(1); rest(); p.press(-1); p.press(1); rest(); p.press(1); p.press(1); p.press(1); rest()
        assertEquals(listOf("song 1", "page 1", "song -1", "song 1", "page 1", "song 1"), did)
    }

    @Test fun readsMapsAndLyrics() {
        assertEquals(150.0, Ride.metres("150 m · Turn left")!!, 0.0); assertEquals(1200.0, Ride.metres("1,2 km")!!, 1e-6); assertNull(Ride.metres("Arriving in 5 min"))
        val w = Sung.read("[00:10.50] One\n[00:12.00]\nno time\n[01:02.25] Two")
        assertEquals(listOf("One", "", "Two"), w.lines); assertEquals(-1, w.line(10_000)); assertEquals(0, w.line(11_000)); assertEquals(2, w.line(70_000))
        assertEquals("Song", Sung.plain("Song (feat. Somebody) - Remastered 2011"))
        assertTrue(Limits(120f, 3000f, 105f).let { it.over(Gauge.SPEED, 121f) && !it.over(Gauge.SPEED, 120f) && it.over(Gauge.RPM, 3001f) && !it.over(Gauge.KPL, 40f) && !it.over(Gauge.SPEED, Float.NaN) })
    }
}
