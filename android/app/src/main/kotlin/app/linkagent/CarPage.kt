package app.linkagent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.abs
import kotlin.math.sin

/** A road that comes closer, with a sun that hums while it speaks. */
private fun road(x: Int, y: Int, t: Float, n: Int, m: Int, loud: Float): Float {
    val mid = (n - 1) / 2f
    val far = m * 0.42f
    val d = abs(x - mid)
    if (y < far) {
        val r = 3.6f + loud * 1.3f * sin(t * 9f + d)
        val up = far - y
        return if (d * d + up * up < r * r) 0.85f - 0.1f * up else 0f
    }
    val near = (y - far) / (m - far)
    val edge = 1.2f + near * mid * 0.86f
    if (abs(d - edge) < 0.6f + near * 0.5f) return 0.45f + 0.35f * near
    if (d > edge) return 0f
    // The dashes run faster the closer they are.
    val along = 1f / (near + 0.12f) + t * 1.4f
    return if (d < 0.5f + near * 0.8f && along % 1.6f < 0.8f) 0.9f else 0.06f
}

@Composable
private fun Card(name: String, n: Int, sub: String = "", end: @Composable () -> Unit = {}, body: @Composable ColumnScope.() -> Unit = {}) =
    Column(Modifier.rise(n).fillMaxWidth().background(Ink.card, RoundedCornerShape(24.dp)).border(1.dp, Ink.hair, RoundedCornerShape(24.dp)).padding(18.dp), Arrangement.spacedBy(16.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) { T(name, size = 17f, weight = 650); if (sub.isNotEmpty()) T(sub, size = 13f, color = Ink.dim) }
            end()
        }
        body()
    }

@Composable
private fun Line(name: String, sub: String, on: Boolean, set: (Boolean) -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
    Column(Modifier.weight(1f).padding(end = 12.dp)) { T(name, size = 15f, weight = 600); if (sub.isNotEmpty()) T(sub, size = 13f, color = Ink.dim) }
    Switch(on, name, set)
}

/** [there] only for pictures of this page. */
@Composable
fun CarPage(v: View, a: Acts, there: List<Car>? = null) {
    val c = LocalContext.current
    // Read again when a switch changed.
    val turn = Drive.turn
    val store = Store.get(c)
    val on = remember(turn) { Drive.on(c) }
    val cars = remember(turn) { there ?: Drive.known(c) }
    val chosen = remember(turn) { Drive.chosen(c) }
    val here by produceState<String?>(null, turn) { while (true) { value = Drive.car(c); delay(2000) } }
    var all by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.padding(8.dp, 0.dp, 20.dp, 0.dp)) { Head("In the car", if (!on) "Switched off" else if (Drive.muted) "Muted for this ride" else here?.let { "Connected to $it" } ?: "Waits for your car") { v.page = Page.SETTINGS } }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp, 10.dp, 20.dp, 28.dp), Arrangement.spacedBy(14.dp)) {
            Card("Speak up in the car", 0, "The music gets quieter, and it says that something came in", { Switch(on, "Speak up in the car") { a.car("car", it) } }) {
                val loud = if (Drive.doing.isEmpty()) 0.15f else 1f
                Field(44, 17, color = if (on) Ink.accent else Ink.dim) { x, y, t -> road(x, y, if (on) t else 0f, 44, 17, loud) }
                Btn(Drive.doing.ifEmpty { "Try it here" }, Modifier.fillMaxWidth(), Kind.STRONG, Draw.PLAY, on = Drive.doing.isEmpty()) { Drive.trial(c.applicationContext) }
                T("It plays on this phone. The next button of your headphones works too.", size = 13f, color = Ink.dim)
                AnimatedVisibility(Drive.muted) { Btn("Speak up again", Modifier.fillMaxWidth(), Kind.OUTLINE) { Drive.unmute() } }
            }
            Card("On headphones", 1, "Only who wrote and in which app, never what", { Switch(remember(turn) { Drive.ears(c) }, "On headphones") { a.car("ears", it) } }) {
                Btn("Hear an example", Modifier.fillMaxWidth(), Kind.OUTLINE, Draw.PLAY, on = Drive.doing.isEmpty()) { Drive.trial(c.applicationContext, true) }
            }
            Card("How you answer in the car", 2) {
                Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) { Icon(Draw.SKIP); Column { T("Next", size = 15f, weight = 600); T("Reads it out. Again: skips to the next one", size = 13f, color = Ink.dim) } }
                Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) { Icon(Draw.PREV); Column { T("Previous", size = 15f, weight = 600); T("Mutes it for this ride. Pressing nothing leaves it for later", size = 13f, color = Ink.dim) } }
                Line("Also by voice", "Say yeah or no. This phone's microphone listens for a few seconds, only after it spoke up", store["car_voice"] == "1") { a.car("car_voice", it) }
            }
            Card("What it tells you", 3, "First only who it is from, in case you are not alone") {
                Line("News from the laptop", "Finished, failed, and what agents write", store["car_laptop"] != "0") { a.car("car_laptop", it) }
                Line("Messages on this phone", "Groups and one-time codes stay silent", store["car_messages"] != "0") { a.car("car_messages", it) }
            }
            Card("Your car", 4, if (cars.isEmpty()) "Pair this phone with your car in Android's Bluetooth settings, and it shows up here" else "It only speaks up while this phone plays through one of these") {
                val few = cars.filter { it.car || it.address in chosen }
                for (x in if (all || few.isEmpty()) cars else few) Line(x.name, "", x.address in chosen) { Drive.choose(c, x, it) }
                AnimatedVisibility(!all && few.isNotEmpty() && few.size < cars.size) { Btn("Show all Bluetooth devices", Modifier.fillMaxWidth(), Kind.OUTLINE) { all = true } }
            }
        }
    }
}
