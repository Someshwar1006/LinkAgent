package app.linkagent

import android.app.Activity
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.provider.MediaStore
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.aspectRatio
import java.io.File
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

@Composable
private fun Part(name: String, sub: String = "", body: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(24.dp)).border(1.dp, Ink.hair, RoundedCornerShape(24.dp)).padding(18.dp), Arrangement.spacedBy(16.dp)) {
        Column { T(name, size = 17f, weight = 650); if (sub.isNotEmpty()) T(sub, size = 13f, color = Ink.dim) }
        body()
    }

@Composable
private fun Flip(name: String, sub: String, on: Boolean, set: (Boolean) -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
    Column(Modifier.weight(1f).padding(end = 12.dp)) { T(name, size = 15f, weight = 600); if (sub.isNotEmpty()) T(sub, size = 13f, color = Ink.dim) }
    Switch(on, name, set)
}

@Composable
private fun <X> Pick(name: String, l: List<Pair<X, String>>, now: X, set: (X) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    T(name, size = 15f, weight = 600)
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        for ((x, n) in l) T(n, Modifier.background(if (x == now) Ink.accent else Ink.button, RoundedCornerShape(14.dp)).press(n, RoundedCornerShape(14.dp)) { set(x) }.padding(14.dp, 9.dp), size = 14f, weight = 600, color = if (x == now) Ink.ink else Ink.text)
    }
}

private val DEMO = mapOf(Gauge.SPEED to 72f, Gauge.RPM to 1900f, Gauge.COOLANT to 88f, Gauge.LOAD to 42f, Gauge.KPL to 21.4f, Gauge.FLOW to 54f, Gauge.INTAKE to 41f, Gauge.KPL_AVG to 18.6f, Gauge.VOLTS to 14.1f, Gauge.MAF to 22f, Gauge.RAIL to 6100f, Gauge.BOOST to 7.2f, Gauge.THROTTLE to 24f, Gauge.KM to 31.4f, Gauge.LITRES to 1.69f, Gauge.POWER to 38f, Gauge.GPS to 71f)

private val DAY = DateTimeFormatter.ofPattern("d MMMM, H:mm")
private fun day(t: Long) = DAY.format(Instant.ofEpochMilli(t).atZone(ZoneId.systemDefault()))

/** Into the phone's own Download folder. */
private fun save(c: Context, name: String, bytes: ByteArray): Boolean = runCatching {
    val u = c.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, ContentValues().apply { put(MediaStore.Downloads.DISPLAY_NAME, name); put(MediaStore.Downloads.MIME_TYPE, "text/csv"); put(MediaStore.Downloads.RELATIVE_PATH, "Download/LinkAgent") })!!
    c.contentResolver.openOutputStream(u)!!.use { it.write(bytes) }
}.isSuccess

/** Two numbers somebody typed: litres, and the kilometres if they are there. */
fun filled(s: String): Pair<Double, Double?>? = Regex("\\d+(?:[.,]\\d+)?").findAll(s).map { it.value.replace(',', '.').toDouble() }.toList().let { if (it.isEmpty() || it[0] <= 0) null else it[0] to it.getOrNull(1) }

/** Everything about the dashboard in the car, and the trips it wrote down. */
@Composable
fun RidePage(v: View) {
    val c = LocalContext.current
    var turn by remember { mutableIntStateOf(0) }
    var said by remember { mutableStateOf("") }
    var open by remember { mutableStateOf<Long?>(null) }
    var gauges by remember { mutableStateOf(false) }
    fun Opt.now() = run { turn; get(c) }
    fun Opt.put(s: String) { set(c, s); turn++ }
    @Composable fun Turn(o: Opt, name: String, sub: String = "") = Flip(name, sub, remember(turn) { o.on(c) }) { o.put(if (it) "1" else "0") }
    val trips = remember(turn) { Trips.all(c) }
    val price = remember(turn) { Opt.PRICE.num(c) }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.padding(8.dp, 0.dp, 20.dp, 0.dp)) { Head("Car dashboard", said.ifEmpty { null }) { v.page = Page.SETTINGS } }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp, 10.dp, 20.dp, 28.dp), Arrangement.spacedBy(14.dp)) {
            // The real one, with made-up numbers: every change shows here at once.
            AndroidView({ x -> DashView(x, Music(x) {}) { DEMO[it] ?: Float.NaN }.apply { isEnabled = false; settings() } }, Modifier.fillMaxWidth().aspectRatio(2280f / 1080).clip(RoundedCornerShape(20.dp)).border(1.dp, Ink.hair, RoundedCornerShape(20.dp))) { d -> if (turn >= 0) d.settings() }
            Btn("Open the dashboard", Modifier.fillMaxWidth(), Kind.STRONG, Draw.CAR) { c.startActivity(Intent(c, DashActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            Part("Trips", "Only on this phone, until you send them somewhere") {
                if (trips.isEmpty()) T("Your drives show up here", size = 14f, color = Ink.dim)
                for (t in trips.take(if (open == -1L) 500 else 5)) Column(Modifier.fillMaxWidth().press(null, RoundedCornerShape(14.dp)) { open = if (open == t.started) null else t.started }.padding(4.dp), Arrangement.spacedBy(4.dp)) {
                    T(day(t.started), size = 15f, weight = 600)
                    T(listOfNotNull("%.1f km".format(t.km), if (t.kpl.isNaN()) null else "%.1f km/l".format(t.kpl), if (t.litres > 0.005) "%.2f l".format(t.litres) else null, if (price > 0 && t.litres > 0) "₹%.0f".format(t.litres * price) else null).joinToString("  ·  "), size = 14f, color = Ink.soft)
                    if (open == t.started) {
                        T("Average %s km/h moving, top %.0f km/h. %d min moving, %d min standing.".format(if (t.average.isNaN()) "–" else "%.0f".format(t.average), t.top, t.moving / 60_000, t.idle / 60_000), size = 13f, color = Ink.dim)
                        val f = Trips.table(c, t)
                        if (f.exists()) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Btn("To laptop", Modifier.weight(1f), Kind.OUTLINE) { Moves.send(c, f, "Trip ${f.name}"); said = "On its way to the laptop" }
                            Btn("To Download", Modifier.weight(1f), Kind.OUTLINE) { said = if (save(c, "Trip ${f.name}", f.readBytes())) "Saved in Download/LinkAgent" else "Could not save it" }
                        }
                        Btn("Delete", Modifier.fillMaxWidth(), Kind.OUTLINE) { v.asks.add(Ask("Delete this trip?", "It cannot be brought back.", listOf("Delete" to { Trips.delete(c, t); turn++ }))) }
                    }
                }
                if (trips.size > 5 && open != -1L) Btn("Show all ${trips.size}", Modifier.fillMaxWidth(), Kind.OUTLINE) { open = -1L }
                if (trips.isNotEmpty()) Btn("All trips as a table, to the laptop", Modifier.fillMaxWidth(), Kind.OUTLINE) { val f = File(c.cacheDir, "trips.csv"); f.writeText(Trips.summary(trips, price)); Moves.send(c, f, "All trips.csv"); said = "On its way to the laptop" }
                Turn(Opt.LOG, "Write down every second", "Speed, revs, fuel and all else, about 0.5 MB an hour")
                Turn(Opt.ROUTE, "With the route", "Where you were. Stays in the file on this phone")
            }
            Part("Exact mileage", "Every car differs a little, so the pump has the last word") {
                val s = Store.get(c)
                val from = remember(turn) { s["ride_tank"] }
                if (from == null) {
                    T("Fill the tank until the pump stops by itself, then press this. At the next full tank LinkAgent learns how much your car really used.", size = 14f, color = Ink.soft)
                    Btn("The tank is full now", Modifier.fillMaxWidth(), Kind.OUTLINE) { s["ride_tank_km"] = "0"; s["ride_tank_l"] = "0"; s["ride_tank"] = "1"; said = "Counting from this full tank"; turn++ }
                } else {
                    val km = remember(turn) { s["ride_tank_km"]?.toDoubleOrNull() ?: 0.0 }
                    val l = remember(turn) { s["ride_tank_l"]?.toDoubleOrNull() ?: 0.0 }
                    T("Since the last full tank: %.0f km and about %.1f l".format(km, l), size = 14f, color = Ink.soft)
                    Btn("I filled it up again", Modifier.fillMaxWidth(), Kind.OUTLINE) {
                        v.asks.add(Ask("How much went in?", "Litres from the pump, then the kilometres your car drove since the last full tank.", listOf("Save" to {}), field = "38.5 612", typed = { x ->
                            val f = filled(x)
                            val fix = f?.let { Tank.fix(it.first, l, km, it.second, Opt.FIX.num(c)) }
                            if (fix != null) { Opt.FIX.set(c, fix.toString()); s["ride_tank_km"] = "0"; s["ride_tank_l"] = "0"; said = "Corrected by %+.0f %%".format((fix - 1) * 100) } else said = "That does not fit. It needs 50 km and 4 l at least"
                            turn++
                        }))
                    }
                }
                T("Now: ${Ride.way.text}" + Opt.FIX.now().toDouble().let { if (it == 1.0) ", not corrected yet" else ", corrected by %+.0f %%".format((it - 1) * 100) }, size = 13f, color = Ink.dim)
                Pick("Fuel", listOf("auto" to "Find out", "diesel" to "Diesel", "petrol" to "Petrol"), Opt.FUEL.now()) { Opt.FUEL.put(it) }
                Pick("Engine in litres", listOf("1.0", "1.2", "1.4", "1.5", "1.6", "2.0", "2.2").map { it to it }, Opt.ENGINE.now()) { Opt.ENGINE.put(it) }
                Btn(if (price > 0) "₹%.2f a litre".format(price) else "Price of a litre", Modifier.fillMaxWidth(), Kind.OUTLINE) { v.asks.add(Ask("Price of a litre", options = listOf("Save" to {}), field = "92.40", typed = { x -> filled(x)?.let { Opt.PRICE.put(it.first.toString()) } })) }
            }
            Part("Warnings", "The dial turns red") {
                Pick("Speed above", listOf("80", "90", "100", "110", "120", "130", "140").map { it to it }, Opt.FAST.now()) { Opt.FAST.put(it) }
                Pick("Revs above", listOf("2500", "3000", "3500", "4000", "4500").map { it to it }, Opt.REV.now()) { Opt.REV.put(it) }
                Pick("Coolant above", listOf("95", "100", "105", "110").map { it to "$it °C" }, Opt.HOT.now()) { Opt.HOT.put(it) }
                Turn(Opt.BLINK, "Blink", "Off: steady red, which draws the eyes off the road less")
            }
            Part("How it looks") {
                Pick("Colour", ACCENTS.keys.map { it to it }, Opt.COLOUR.now()) { Opt.COLOUR.put(it) }
                Turn(Opt.INTRO, "Animation when it opens")
                Turn(Opt.SPARK, "Animation when the engine starts")
                Turn(Opt.GFORCE, "G-meter", "Off: a clock instead")
                val all = Gauge.entries.map { it.name to it.label }
                fun slot(o: Opt, i: Int, n: String) = o.put(Opt.get0(o, c).toMutableList().also { it[i] = n }.joinToString(","))
                if (!gauges) Btn("Choose the gauges", Modifier.fillMaxWidth(), Kind.OUTLINE) { gauges = true }
                else listOf(Opt.BIG to "Big dial", Opt.SMALL to "Small dial", Opt.TILES to "Number").forEach { (o, n) -> val l = remember(turn) { Opt.get0(o, c) }; l.forEachIndexed { i, g -> Pick("$n ${i + 1}: ${Gauge.valueOf(g).label}", all, g) { slot(o, i, it) } } }
            }
            Part("Google Maps", "Start the directions in Maps, go to the home screen so that it shrinks, and open the dashboard") {
                Turn(Opt.TURN, "Big before a turn", "Needs the notifications of Maps")
                Pick("How far before", listOf("100", "150", "200", "300", "500").map { it to "$it m" }, Opt.NEAR.now()) { Opt.NEAR.put(it) }
                if (!remember(turn) { Ride.linked(c) }) Btn("Let the dashboard come back by itself", Modifier.fillMaxWidth(), Kind.OUTLINE) { (c as? Activity)?.let { a -> Ride.join(a) { said = it } }; turn++ }
            }
            Part("Music, buttons and messages") {
                Turn(Opt.KEYS, "Press next or back twice for another page", "One press still changes the song, half a second later")
                Turn(Opt.SONG, "Show a new song for a moment")
                Turn(Opt.WORDS, "Lyrics", "From lrclib.net, which gets the title, artist, album and length")
                Turn(Opt.MAIL, "Show who wrote", "Never what")
            }
            Part("Adapter") {
                val l = remember(turn) { Ride.boxes(c) }
                val now = remember(turn) { Ride.box(c)?.address ?: "" }
                if (l.isEmpty()) T("Pair the OBD adapter in Android's Bluetooth settings. Other car apps have to be closed while this one uses it.", size = 14f, color = Ink.dim)
                else Pick("Which one it is", l.map { it.address to (runCatching { it.name }.getOrNull() ?: it.address) }, now) { Opt.ADAPTER.put(it) }
                Turn(Opt.AUTO, "Open by itself in the car", "When one of the cars from \"In the car\" connects")
            }
        }
    }
}

private fun Opt.Companion.get0(o: Opt, c: Context) = o.gauges(c).map { it.name }
