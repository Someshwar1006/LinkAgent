package app.linkagent

import java.io.InputStream
import java.io.OutputStream
import kotlin.math.abs

/** Everything a dial can show. Those with a [pid] come from the car, the others are worked out from them. */
enum class Gauge(val label: String, val unit: String, val most: Float, val pid: Int = -1, val least: Float = 0f, val digits: Int = 0) {
    SPEED("Speed", "km/h", 160f, 0x0D), RPM("Revs", "rpm", 5000f, 0x0C), COOLANT("Coolant", "°C", 120f, 0x05, 30f), LOAD("Load", "%", 100f, 0x04), THROTTLE("Throttle", "%", 100f, 0x11),
    INTAKE("Intake", "°C", 80f, 0x0F), MAF("MAF", "g/s", 100f, 0x10, digits = 1), MAP("Manifold", "kPa", 255f, 0x0B), BARO("Air", "kPa", 110f, 0x33), RAIL("Fuel rail", "psi", 26000f, 0x23),
    VOLTS("Battery", "V", 16f, 0x42, 10f, 1), TANK("Tank", "%", 100f, 0x2F), OIL("Oil", "°C", 140f, 0x5C, 30f), OUTSIDE("Outside", "°C", 50f, 0x46), RATE("Fuel rate", "l/h", 20f, 0x5E, digits = 1),
    LAMBDA("Lambda", "", 2f, 0x44, digits = 2), BOOST("Boost", "psi", 25f, digits = 1), FLOW("Fuel flow", "cc/min", 200f), KPL("KPL", "km/l", 40f, digits = 1), KPL_AVG("KPL avg", "km/l", 40f, digits = 1),
    POWER("Power", "hp", 120f), GPS("GPS speed", "km/h", 160f), KM("Distance", "km", 100f, digits = 1), LITRES("Used", "l", 10f, digits = 2);

    companion object { val READ = entries.filter { it.pid >= 0 } }
}

/** What the car's answers mean. The formulas are those of the standard, SAE J1979. */
object Pid {
    /** The bytes after "41 xx". Null if the answer is something else, or too short. */
    fun bytes(answer: String, pid: Int): IntArray? {
        val head = "41%02X".format(pid)
        for (line in answer.split('\r', '\n', '>')) {
            val s = line.filter { !it.isWhitespace() }.uppercase()
            val at = s.indexOf(head)
            // Nothing but hex digits, or it is a message that happens to contain the same letters.
            if (at < 0 || at % 2 != 0 || s.length % 2 != 0 || s.any { it !in "0123456789ABCDEF" }) continue
            return IntArray((s.length - at - 4) / 2) { s.substring(at + 4 + it * 2, at + 6 + it * 2).toInt(16) }
        }
        return null
    }

    fun value(pid: Int, b: IntArray): Float? {
        fun two() = if (b.size < 2) null else b[0] * 256f + b[1]
        if (b.isEmpty()) return null
        return when (pid) {
            0x04, 0x11, 0x2F -> b[0] * 100f / 255
            0x05, 0x0F, 0x46, 0x5C -> b[0] - 40f
            0x0B, 0x33, 0x0D -> b[0].toFloat()
            0x0C -> two()?.div(4)
            0x10 -> two()?.div(100)
            // 10 kPa each, shown in psi.
            0x23 -> two()?.times(10 * 0.1450377f)
            0x42 -> two()?.div(1000)
            0x44 -> two()?.times(2f / 65536)
            0x5E -> two()?.div(20)
            else -> null
        }
    }

    /** Which values a car has, from the answer to 00, 20, 40... */
    fun supported(from: Int, b: IntArray): Set<Int> = (0 until minOf(b.size, 4) * 8).filter { b[it / 8] and (0x80 shr (it % 8)) != 0 }.map { from + 1 + it }.toSet()
}

/** Litres, from what the engine breathes. Every way that exists, the most exact one first. */
object Fuel {
    enum class Way(val text: String) {
        RATE("Measured by the car"), LAMBDA("From air and mixture"), AIR("From air"), DIESEL("From air and load"), DENSITY("From pressure and revs"), NONE("This car does not say enough")
    }

    /** Air for each part of fuel, by weight, and grams in a litre. */
    fun ratio(diesel: Boolean) = if (diesel) 14.5 else 14.7
    fun weight(diesel: Boolean) = if (diesel) 832.0 else 745.0

    fun way(has: Set<Int>, diesel: Boolean): Way = when {
        0x5E in has -> Way.RATE
        // A diesel always breathes more than it needs, and how much more is not what it says here.
        0x10 in has -> if (diesel) (if (0x04 in has) Way.DIESEL else Way.AIR) else if (0x44 in has) Way.LAMBDA else Way.AIR
        0x0B in has && 0x0C in has -> Way.DENSITY
        else -> Way.NONE
    }

    /** Cars without fuel trims are diesels. Some say it themselves. */
    fun diesel(has: Set<Int>, type: Int?): Boolean = when (type) { 1, 9, 17 -> false; 4, 19, 23 -> true; else -> 0x06 !in has }

    /** Litres an hour. [litres]: the size of the engine, for cars that only know their pressure. */
    fun rate(way: Way, diesel: Boolean, v: (Gauge) -> Float, litres: Double = 1.4): Double? {
        fun get(g: Gauge) = v(g).takeIf { !it.isNaN() }?.toDouble()
        val rpm = get(Gauge.RPM) ?: 0.0
        if (way != Way.NONE && rpm < 50) return 0.0
        /** A diesel burns with about a third too much air at full load, and with far more below that. */
        fun lean(air: Double): Double? = if (diesel) get(Gauge.LOAD)?.let { air * (it / 100) / (ratio(true) * 1.3) } else air / ratio(false)
        val grams = when (way) {
            Way.RATE -> return get(Gauge.RATE)
            Way.LAMBDA -> get(Gauge.MAF)?.let { it / (ratio(false) * (get(Gauge.LAMBDA)?.takeIf { l -> l in 0.5..1.6 } ?: 1.0)) }
            Way.AIR -> get(Gauge.MAF)?.let { it / (ratio(diesel) * if (diesel) 2.5 else 1.0) }
            Way.DIESEL -> get(Gauge.MAF)?.let(::lean)
            Way.DENSITY -> {
                val kpa = get(Gauge.MAP) ?: return null
                val kelvin = (get(Gauge.INTAKE) ?: 35.0) + 273.15
                // Four strokes: each cylinder breathes every second turn. 85 % full, air has 28.97 g/mol.
                lean(kpa * litres * 0.85 * rpm / 120 * 28.97 / (8.314 * kelvin))
            }
            Way.NONE -> null
        } ?: return null
        return grams * 3600 / weight(diesel)
    }

    /** What all earlier estimates have to be multiplied with, once the pump said how much it really was. Null if that cannot be right. */
    fun fix(real: Double, guessed: Double): Double? = if (guessed < 4 || real < 4) null else (real / guessed).takeIf { it in 0.4..2.5 }
}

/** Seconds from standing to 100 km/h, and for a quarter of a mile. Between two readings it counts evenly. */
class Sprint {
    private var from = -1L
    private var far = 0.0
    private var speed = 0f
    private var at = 0L
    private var done = 0
    var hundred = Float.NaN; private set
    var quarter = Float.NaN; private set

    fun add(ms: Long, kmh: Float) {
        val dt = ms - at
        if (kmh < 1f) { from = ms; far = 0.0; done = 0 } else if (from >= 0 && dt in 1..3000) {
            val before = far
            far += (speed + kmh) / 2 / 3.6 * dt / 1000
            if (done and 1 == 0 && kmh >= 100) { done = done or 1; keep((at + dt * (100 - speed) / (kmh - speed).coerceAtLeast(0.1f) - from) / 1000f)?.let { hundred = least(hundred, it) } }
            if (done and 2 == 0 && far >= 402.336) { done = done or 2; keep((at + dt * ((402.336 - before) / (far - before)).toFloat() - from) / 1000f)?.let { quarter = least(quarter, it) } }
        } else if (dt > 3000) from = -1
        speed = kmh
        at = ms
    }

    private fun keep(s: Float) = s.takeIf { it in 2f..120f }
    private fun least(a: Float, b: Float) = if (a.isNaN()) b else minOf(a, b)
}

/** The little box under the steering wheel. It speaks ELM327: short words in, hex out, ">" when it is done. */
class Elm(private val from: InputStream, private val to: OutputStream, private val now: () -> Long = System::currentTimeMillis, private val nap: (Long) -> Unit = Thread::sleep) {
    class Gone(s: String) : Exception(s)

    var has: Set<Int> = emptySet(); private set
    var type: Int? = null; private set
    /** The box need not wait whether a second part of the car answers as well. Three times as fast, if it can do that. */
    private var one = ""

    fun ask(word: String, ms: Long = 2500): String {
        while (from.available() > 0) from.read()
        to.write((word + "\r").toByteArray()); to.flush()
        val s = StringBuilder()
        val end = now() + ms
        while (now() < end) {
            if (from.available() == 0) { nap(2); continue }
            val b = from.read()
            if (b < 0) throw Gone("closed")
            if (b == '>'.code) return s.toString()
            // Some boxes send empty bytes in between.
            if (b != 0) s.append(b.toChar())
        }
        // Whatever still comes belongs to no question.
        return s.toString()
    }

    /** True once the car itself answers. */
    fun begin(): Boolean {
        ask("ATZ", 4000)
        for (s in listOf("ATE0", "ATL0", "ATS0", "ATH0", "ATAT1", "ATSP0")) ask(s)
        // The first question makes it look for the car's language, which takes a while.
        val first = Pid.bytes(ask("0100", 12_000), 0) ?: return false
        var l = Pid.supported(0, first)
        for (p in listOf(0x20, 0x40)) if (p in l) Pid.bytes(ask("01%02X".format(p)), p)?.let { l = l + Pid.supported(p, it) } else break
        has = l
        if (0x51 in l) type = Pid.bytes(ask("0151"), 0x51)?.firstOrNull()
        one = if (Pid.bytes(ask("010C1"), 0x0C) != null) "1" else ""
        return true
    }

    /** Null if the car stays silent, which it also does when it is switched off. */
    fun read(g: Gauge): Float? = Pid.bytes(ask("01%02X".format(g.pid) + one, 1500), g.pid)?.let { Pid.value(g.pid, it) }

    /** Of the battery, which works in every car. */
    fun volts(): Float? = Regex("\\d+\\.\\d+").find(ask("ATRV"))?.value?.toFloatOrNull()?.takeIf { abs(it - 12) < 6 }
}
