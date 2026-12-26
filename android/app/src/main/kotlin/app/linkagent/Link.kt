package app.linkagent

import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.animation.core.spring
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How the two are connected right now, what is switched off, and a way to try again. */
@Composable
fun LinkPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding().padding(20.dp, 0.dp, 20.dp, 24.dp), Arrangement.spacedBy(20.dp)) {
    val c = LocalContext.current
    val scope = rememberCoroutineScope()
    val beats = remember { mutableStateListOf<Float>() }
    var ms by remember { mutableStateOf<Int?>(null) }
    var trying by remember { mutableStateOf(false) }
    val near = t.way == Way.LOCAL
    LaunchedEffect(near) { while (near) { ms = a.ping()?.also { beats += it.toFloat(); if (beats.size > 40) beats.removeAt(0) }; delay(2000) }; ms = null }
    val now by produceState(System.currentTimeMillis() / 1000) { while (true) { delay(1000); value = System.currentTimeMillis() / 1000 } }
    val mine by produceState<Int?>(null, now / 4) { value = withContext(Dispatchers.IO) { signal(c) } }
    val (text, color) = wayText(t)
    Head("Link", null)
    val shape = RoundedCornerShape(28.dp)
    Column(Modifier.rise(0).fillMaxWidth().background(Ink.card, shape).border(1.dp, Ink.hair, shape).padding(16.dp, 22.dp, 16.dp, 18.dp), Arrangement.spacedBy(16.dp)) {
        val flow by animateFloatAsState(if (t.here) 1f else 0f, tween(600), label = "flow")
        // The faster the answer, the faster the messages run.
        Bridge(Modifier, 0, flow, false, tempo = if (t.way == Way.RELAY) 0.7f else if ((ms ?: 0) > 120) 0.8f else 1.3f)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Pulse(color, t.here)
            Column(Modifier.weight(1f)) {
                T(text, size = 17f, weight = 650)
                T(if (t.here) "with ${t.laptop.name.ifEmpty { v.name }}" else "It connects by itself as soon as it can.", size = 13f, color = Ink.dim, lines = 2)
            }
            if (trying) Ring(Modifier.size(28.dp), true)
        }
    }
    Row(Modifier.rise(1).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        Fact("Answers in", if (t.way == Way.RELAY) "Internet" else ms?.let { "$it ms" } ?: "No answer", Modifier.weight(1f)) { Trace(beats, Modifier.height(26.dp), if ((ms ?: 0) > 150) Color(0xFFFFB87A) else Ink.accent, 26, 5) }
        Fact("Wi-Fi here", mine?.let { "$it%" } ?: "Off", Modifier.weight(1f)) { Bars(mine ?: 0) }
    }
    Row(Modifier.rise(2).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        Fact("Last sync", if (t.heard == 0L) "Never" else ago(now - t.heard), Modifier.weight(1f)) { T(if (t.heard == 0L) "Nothing has come yet" else clock(t.heard), size = 13f, color = Ink.dim, lines = 1) }
        val there = t.laptop.vitals?.signal
        Fact("Wi-Fi there", there?.let { "$it%" } ?: if (t.here) "Cable or off" else "Unknown", Modifier.weight(1f)) { Bars(there ?: 0) }
    }
    Btn(if (trying) "Trying every way" else "Reconnect", Modifier.rise(3).fillMaxWidth(), Kind.STRONG, Draw.AGAIN, 52.dp, !trying) { scope.launch { trying = true; val t0 = System.currentTimeMillis(); a.reconnect(); delay((900 - (System.currentTimeMillis() - t0)).coerceAtLeast(0)); trying = false } }
    Column(Modifier.rise(4), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        T("Ways to the laptop", Modifier.semantics { heading() }, size = 14f, weight = 600, color = Ink.dim)
        Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).padding(16.dp, 4.dp)) {
            val roads = remember(now / 4) { Roads.look(c) }
            Road(Draw.PHONE, "USB cable", near && t.via == Via.CABLE, if (roads.cable) "Plugged in" else "Not plugged in", roads.cable)
            Road(Draw.SPOT, "Wi-Fi", near && t.via == Via.WIFI, if (roads.wifi) "On" else "Off", roads.wifi)
            Road(Draw.BLUE, "Bluetooth", near && t.via == Via.BLUE, if (roads.blue == null) "Not paired yet" else if (roads.blue) "Ready when the Wi-Fi goes" else "Switched off", roads.blue == true)
            Road(Draw.LINK, "Internet, from anywhere", t.way == Way.RELAY, if (roads.relay) "Ready" else "Not set up", roads.relay)
        }
    }
    BlueCard(a)
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        T(if (v.steps.isEmpty()) "Everything is switched on" else "Switched off", Modifier.semantics { heading() }, size = 14f, weight = 600, color = if (v.steps.isEmpty()) Ink.good else Ink.dim)
        if (v.steps.isNotEmpty()) Column(Modifier.background(Ink.card, RoundedCornerShape(22.dp)).padding(4.dp)) { for (s in v.steps) Option(s.icon, s.title, s.text) { a.step(s) } }
    }
}

fun ago(s: Long) = when { s < 5 -> "Just now"; s < 60 -> "$s s ago"; s < 3600 -> "${s / 60} min ago"; s < 86_400 -> "${s / 3600} h ago"; else -> "${s / 86_400} days ago" }

@Composable
private fun Fact(name: String, value: String, m: Modifier, below: @Composable () -> Unit) = Column(m.background(Ink.card, RoundedCornerShape(22.dp)).padding(16.dp, 14.dp), Arrangement.spacedBy(6.dp)) {
    T(name, size = 13f, weight = 600, color = Ink.dim, lines = 1)
    T(value, size = 19f, weight = 650, lines = 1)
    Box(Modifier.fillMaxWidth().height(26.dp), Alignment.CenterStart) { below() }
}

/** Rising bars, as many lit as the signal is strong. */
@Composable
private fun Bars(value: Int) {
    val v by animateFloatAsState(value / 100f, spring(0.7f, 200f), label = "bars")
    Canvas(Modifier.size(96.dp, 22.dp)) {
        val n = 12
        val w = size.width / n
        for (i in 0 until n) {
            val h = size.height * (0.25f + 0.75f * (i + 1) / n)
            drawLine(lerp(Ink.unlit, Ink.accent, (v * n - i).coerceIn(0f, 1f)), Offset((i + 0.5f) * w, size.height), Offset((i + 0.5f) * w, size.height - h + w * 0.25f), w * 0.5f, androidx.compose.ui.graphics.StrokeCap.Round)
        }
    }
}

@Composable
private fun Road(icon: String, name: String, used: Boolean, state: String, on: Boolean) = Row(Modifier.fillMaxWidth().heightIn(min = 52.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
    Icon(icon, color = if (used) Ink.accent else if (on) Ink.soft else Ink.dim)
    T(name, Modifier.weight(1f), size = 15f, weight = 600, color = if (on || used) Ink.text else Ink.dim, lines = 1)
    if (used) Box(Modifier.background(Ink.accent, CircleShape).padding(10.dp, 3.dp)) { T("In use", size = 12.5f, weight = 650, color = Ink.ink, lines = 1) } else T(state, size = 13f, color = Ink.dim, lines = 1)
}

/** Bluetooth with the laptop: how it stands, and the one button that pairs the two. */
@Composable
fun BlueCard(a: Acts, said: BlueState? = null) {
    val c = LocalContext.current
    // Pairing happens in windows of Android, so nothing tells this page when it is done.
    val state by produceState(said ?: BlueState.of(c)) { while (said == null) { delay(1500); value = BlueState.of(c) } }
    val shape = RoundedCornerShape(24.dp)
    Column(Modifier.fillMaxWidth().background(Ink.card, shape).border(1.dp, Ink.hair, shape).padding(18.dp), Arrangement.spacedBy(14.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Icon(if (state == BlueState.PAIRED) Draw.CHECK else Draw.BLUE, color = if (state == BlueState.PAIRED) Ink.good else Ink.dim)
            Column(Modifier.weight(1f)) {
                T(if (state == BlueState.PAIRED) "Paired over Bluetooth" else "Bluetooth with the laptop", Modifier.semantics { heading() }, size = 16f, weight = 650)
                T(state.text, size = 13f, color = Ink.dim)
            }
        }
        if (state == BlueState.NEW || state == BlueState.OFF) for ((n, line) in listOf("Stay in the same Wi-Fi as the laptop and tap Pair", "Phone and laptop show the same number", "Confirm it on both").withIndex())
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(24.dp).background(Ink.button, CircleShape), Alignment.Center) { T("${n + 1}", size = 13f, weight = 650) }
                T(line, size = 14f, color = Ink.soft)
            }
        when (state) {
            BlueState.NEW, BlueState.OFF -> Btn("Pair", Modifier.fillMaxWidth(), Kind.STRONG, Draw.BLUE) { a.pairBlue() }
            // Nothing is left to do, so there is nothing that looks like a step.
            BlueState.PAIRED -> Btn("Having trouble?", kind = Kind.PLAIN, height = 36.dp) { a.pairBlue() }
            else -> {}
        }
    }
}

enum class BlueState(val text: String) {
    NONE("This phone has no Bluetooth."), OFF("Bluetooth is switched off. Pair switches it on."), NEW("Not paired yet. This phone keeps its own sound until you choose Phone to laptop."),
    PAIRING("Pairing now. Confirm the number on both screens."),
    PAIRED("Nothing left to do. This phone keeps its own sound until you choose Phone to laptop.");

    companion object {
        fun of(c: android.content.Context): BlueState = runCatching {
            val b = Near.get(c).blue
            if (b.adapter == null) NONE else if (b.adapter?.isEnabled != true) OFF else if (b.paired) PAIRED else if (b.pairing) PAIRING else NEW
        }.getOrDefault(NEW)
    }
}

/** Which ways are open at all. [blue] is null while the two are not paired over Bluetooth. */
class Roads(val cable: Boolean, val wifi: Boolean, val blue: Boolean?, val relay: Boolean) {
    companion object {
        fun look(c: android.content.Context): Roads = runCatching {
            val b = c.registerReceiver(null, android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED))
            val near = Near.get(c).blue
            Roads(b?.getIntExtra(android.os.BatteryManager.EXTRA_PLUGGED, 0) == android.os.BatteryManager.BATTERY_PLUGGED_USB, signal(c) != null,
                if (near.paired) near.adapter?.isEnabled == true else null, Store.get(c).laptop?.optJSONObject("relay") != null)
        }.getOrDefault(Roads(false, true, null, false))
    }
}
