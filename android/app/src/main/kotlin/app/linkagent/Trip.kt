package app.linkagent

import android.content.Context
import org.json.JSONObject
import java.io.BufferedWriter
import java.io.File
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs

/** The true speed. The car's own number is whole and often a bit high, GPS is exact but sometimes gone. So GPS teaches how far off the car is. */
class Pace(var factor: Double = 1.0) {
    /** [gps] only when it is fresh and sure of itself. */
    fun speed(car: Float, gps: Float): Float {
        // GPS wanders about while the car stands.
        if (!car.isNaN() && car < 1f) return 0f
        if (!car.isNaN() && !gps.isNaN() && car > 40 && gps > 40) (gps / car).toDouble().takeIf { abs(it - 1) < 0.15 }?.let { factor += (it - factor) * 0.005 }
        return if (!gps.isNaN()) gps.let { if (car.isNaN() && it < 2.5f) 0f else it } else if (!car.isNaN()) (car * factor).toFloat() else Float.NaN
    }
}

/** Adds up one trip. Between two readings both speed and fuel change evenly; longer gaps are not made up. */
class Trip(val started: Long) {
    var ended = started
    var km = 0.0
    var litres = 0.0
    /** The part of the way for which the fuel is known. Only this may be divided by the litres. */
    var fuelKm = 0.0
    var top = 0f
    var moving = 0L
    var idle = 0L
    var rpm = 0f
    var coolant = Float.NaN
    private var speed = Float.NaN
    private var rate = Double.NaN

    fun add(t: Long, kmh: Float, lph: Double, rev: Float, heat: Float) {
        val dt = t - ended
        if (dt <= 0) return
        if (dt <= GAP) {
            var way = 0.0
            if (!kmh.isNaN() && !speed.isNaN()) {
                way = (kmh + speed) / 2.0 * dt / 3_600_000
                km += way
                if (kmh > 1) moving += dt else if (rev > 300) idle += dt
                // One reading alone may be a mistake.
                top = maxOf(top, minOf(kmh, speed))
            }
            if (!lph.isNaN() && !rate.isNaN()) { litres += (lph + rate) / 2 * dt / 3_600_000; fuelKm += way }
        }
        if (!rev.isNaN()) rpm = maxOf(rpm, rev)
        if (!heat.isNaN()) coolant = if (coolant.isNaN()) heat else maxOf(coolant, heat)
        speed = kmh; rate = lph; ended = t
    }

    val kpl get() = if (litres > 0.02 && fuelKm > 0.1) fuelKm / litres else Double.NaN
    /** Only while it moves, and with every stop. */
    val average get() = if (moving > 10_000) km / (moving / 3_600_000.0) else Double.NaN
    val overall get() = if (ended - started > 10_000) km / ((ended - started) / 3_600_000.0) else Double.NaN

    fun json(): JSONObject = JSONObject().put("from", started).put("to", ended).put("km", km).put("l", litres).put("fuel_km", fuelKm).put("top", top.toDouble()).put("moving", moving).put("idle", idle).put("rpm", rpm.toDouble())
        .apply { if (!coolant.isNaN()) put("coolant", coolant.toDouble()) }

    companion object {
        const val GAP = 5_000L
        fun from(o: JSONObject) = Trip(o.getLong("from")).apply {
            ended = o.getLong("to"); km = o.getDouble("km"); litres = o.getDouble("l"); fuelKm = o.getDouble("fuel_km"); top = o.getDouble("top").toFloat(); moving = o.getLong("moving"); idle = o.getLong("idle")
            rpm = o.getDouble("rpm").toFloat(); coolant = o.optDouble("coolant", Double.NaN).toFloat()
        }
    }
}

/** What was burned since the last full tank, and what the pump said. */
object Tank {
    /**
     * The new correction. [real] litres from the pump, [guess] litres and [km] as counted here with the correction [now],
     * [odometer] what the car itself drove. Parts driven without this app are added in the same proportion. Null if it cannot be right.
     */
    fun fix(real: Double, guess: Double, km: Double, odometer: Double?, now: Double): Double? {
        if (km < 50 || odometer != null && km < odometer * 0.5) return null
        val whole = if (odometer != null) guess * maxOf(1.0, odometer / km) else guess
        return Fuel.fix(real, whole)?.let { now * it }?.takeIf { it in 0.3..3.0 }
    }
}

/** Trips on this phone, each a table with a line for every second and a few sums. They never leave it by themselves. */
object Trips {
    const val HEAD = "time,seconds,speed_kmh,car_kmh,gps_kmh,rpm,load_pct,throttle_pct,coolant_c,intake_c,maf_gs,map_kpa,boost_psi,rail_psi,battery_v,fuel_lph,kpl,km,litres,lat,lon,alt_m"
    private val NAME = DateTimeFormatter.ofPattern("yyyy-MM-dd HH-mm-ss", Locale.US)

    fun dir(c: Context) = File(c.filesDir, "trips").apply { mkdirs() }
    fun name(t: Trip): String = NAME.format(Instant.ofEpochMilli(t.started).atZone(ZoneId.systemDefault()))
    fun table(c: Context, t: Trip) = File(dir(c), name(t) + ".csv")
    private fun sums(c: Context, t: Trip) = File(dir(c), name(t) + ".json")

    fun all(c: Context): List<Trip> = dir(c).listFiles { f -> f.extension == "json" }.orEmpty().mapNotNull { f -> runCatching { Trip.from(JSONObject(f.readText())) }.getOrNull() }.sortedByDescending { it.started }

    /** Written beside and then moved, so that an empty battery leaves the old one. */
    fun keep(c: Context, t: Trip) { val f = sums(c, t); File(f.path + ".new").let { it.writeText(t.json().toString()); it.renameTo(f) } }
    fun delete(c: Context, t: Trip) { table(c, t).delete(); sums(c, t).delete() }

    fun open(c: Context, t: Trip): BufferedWriter { val f = table(c, t); val new = f.length() == 0L; return java.io.FileOutputStream(f, true).bufferedWriter().apply { if (new) { write(HEAD); newLine() } } }

    fun cell(v: Float, digits: Int): String = if (v.isNaN()) "" else String.format(Locale.US, "%.${digits}f", v)

    /** Every trip in one line, for a spreadsheet. */
    fun summary(l: List<Trip>, price: Double): String = buildString {
        append("start,end,km,litres,kpl,average_moving_kmh,average_kmh,top_kmh,moving_min,idle_min,max_rpm,max_coolant_c,cost\n")
        for (t in l.sortedBy { it.started }) append(listOf(name(t), NAME.format(Instant.ofEpochMilli(t.ended).atZone(ZoneId.systemDefault())), cell(t.km.toFloat(), 2), cell(t.litres.toFloat(), 3), cell(t.kpl.toFloat(), 2), cell(t.average.toFloat(), 1),
            cell(t.overall.toFloat(), 1), cell(t.top, 1), cell(t.moving / 60000f, 1), cell(t.idle / 60000f, 1), cell(t.rpm, 0), cell(t.coolant, 0), if (price > 0) cell((t.litres * price).toFloat(), 2) else "").joinToString(",")).append('\n')
    }
}
