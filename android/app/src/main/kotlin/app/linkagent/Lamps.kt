package app.linkagent

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.sin

/** The lights of the laptop's keyboard and mouse. [mouse] is "on", "ask" or nothing. */
data class Lamps(val out: Boolean = false, val dark: Boolean = false, val keyboard: Boolean = false, val mouse: String = "", val mode: Int = 0, val colours: String = "", val night: Pair<Int, Int>? = null) {
    fun at(slot: Int): Color {
        val n = colours.takeIf { it.length >= slot * 6 + 6 }?.substring(slot * 6, slot * 6 + 6)?.toIntOrNull(16) ?: 0
        return Color(0xFF000000 or n.toLong())
    }
}

/** Small moving pictures of a keyboard. */
object Lamp {
    private fun key(x: Int, y: Int) = x % 2 == 0 && y % 2 == 1
    fun keys(x: Int, y: Int, t: Float) = if (key(x, y)) 0.35f + 0.65f * (0.5f + 0.5f * sin(t * 1.1f - x * 0.15f)) else 0f
    fun wave(x: Int, y: Int, t: Float) = if (key(x, y)) (1f - abs((t * 6f + y) % 30f - x) / 6f).coerceIn(0.16f, 1f) else 0f
}

/** Name on the key, how the laptop calls it, its place and its width. */
private class Key(val label: String, val name: String, val slot: Int, val wide: Float = 1f)

private fun row(r: Int, first: Int, names: String) = names.split(' ').mapIndexed { i, n -> Key(n.uppercase(), n, r * 21 + first + i) }

/** The part of the keyboard that fits a phone. */
private val BOARD = listOf(
    listOf(Key("ESC", "esc", 0)) + row(0, 1, "f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12"),
    row(1, 0, "` 1 2 3 4 5 6 7 8 9 0 - ="),
    listOf(Key("TAB", "tab", 42, 1.4f)) + row(2, 1, "q w e r t y u i o p") + Key("DEL", "delete", 56, 1.4f),
    listOf(Key("CAPS", "caps", 63, 1.7f)) + row(3, 1, "a s d f g h j k l") + Key("ENTER", "enter", 76, 1.9f),
    listOf(Key("SHIFT", "shift", 84, 2.1f)) + row(4, 2, "z x c v b n m") + Key("\u2191", "up", 99) + Key("SHIFT", "shift", 97, 1.9f),
    listOf(Key("CTRL", "ctrl", 105, 1.5f), Key("WIN", "win", 106, 1.3f), Key("ALT", "alt", 107, 1.3f), Key("SPACE", "space", 111, 4.6f), Key("\u2190", "left", 119), Key("\u2193", "down", 120), Key("\u2192", "right", 121)),
)

private val PAINT = listOf("red" to 0xFFFF3B30, "orange" to 0xFFFF7A1A, "yellow" to 0xFFFFCC1A, "green" to 0xFF34E05A, "cyan" to 0xFF22E3E3, "blue" to 0xFF3D6BFF, "purple" to 0xFF9B4DFF, "pink" to 0xFFFF3D8F, "white" to 0xFFFFFFFF).map { it.first to Color(it.second) }
private val MOVES = listOf("breathing", "spectrum", "flow", "spin", "bloom", "shuttle", "rain", "meteor", "ripple", "grid", "tide")
private val NUMBER = mapOf(2 to "breathing", 3 to "spin", 4 to "spectrum", 5 to "flow", 6 to "bloom", 8 to "shuttle", 9 to "rain", 10 to "meteor", 12 to "ripple", 14 to "grid", 15 to "tide")

const val MOUSE_RULE = "sudo cp tools/60-linkagent-mouse.rules /etc/udev/rules.d/"

@Composable
fun LampsPage(t: Talk, v: View, a: Acts) {
    val l = t.laptop.lights ?: Lamps()
    var paint by remember { mutableStateOf(PAINT[5]) }
    // What was tapped shows at once. The laptop's own word replaces it.
    val mine = remember(l.colours) { mutableStateMapOf<String, Color>() }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding().navigationBarsPadding().padding(20.dp, 0.dp, 20.dp, 28.dp), Arrangement.spacedBy(20.dp)) {
        Row(Modifier.offset(x = (-14).dp)) { Head("Keyboard", if (!l.keyboard) "The laptop does not see its keyboard" else if (l.out) "Lights out" else if (l.dark) "Dark" else NUMBER[l.mode]?.let { "Effect: $it" } ?: "Your colours") { v.page = Page.MAIN } }
        Column(Modifier.fillMaxWidth().rise(0).background(Ink.card, RoundedCornerShape(24.dp)).border(1.dp, Ink.hair, RoundedCornerShape(24.dp)).padding(10.dp, 14.dp), Arrangement.spacedBy(5.dp)) {
            for (r in BOARD) Row(Modifier.fillMaxWidth().height(38.dp), Arrangement.spacedBy(3.dp)) {
                for (k in r) {
                    val lit = mine[k.name] ?: if (l.mode == 16) l.at(k.slot) else Color.Black
                    val c by animateColorAsState(if (l.out || l.dark || lit.luminance() < 0.004f) Ink.button else lit, tween(260), label = "key")
                    Box(Modifier.weight(k.wide).fillMaxHeight().background(c, RoundedCornerShape(7.dp)).press("${k.name} ${paint.first}", RoundedCornerShape(7.dp), l.keyboard) {
                        mine[k.name] = paint.second
                        a.quietly("make the key ${k.name} ${paint.first}")
                    }, Alignment.Center) { T(k.label, size = if (k.label.length > 2) 8f else 11f, weight = 650, color = if (c.luminance() > 0.35f) Ink.ink else Ink.text, lines = 1) }
                }
            }
        }
        Row(Modifier.fillMaxWidth().rise(1), Arrangement.SpaceBetween) {
            for (p in PAINT) Box(Modifier.size(34.dp).border(2.dp, if (p == paint) Ink.text else Color.Transparent, CircleShape).padding(5.dp).background(p.second, CircleShape).press(p.first, CircleShape) { paint = p })
        }
        Row(Modifier.fillMaxWidth().rise(2), Arrangement.spacedBy(10.dp)) {
            Btn("All ${paint.first}", Modifier.weight(1f), Kind.STRONG, on = l.keyboard) { a.quietly("keyboard ${paint.first}") }
            Btn("Rainbow", Modifier.weight(1f), on = l.keyboard) { a.quietly("keyboard rainbow") }
        }
        Column(Modifier.rise(3), Arrangement.spacedBy(10.dp)) {
            T("Moving effects", size = 14f, weight = 600, color = Ink.dim)
            Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                for (m in MOVES) Btn(m.replaceFirstChar(Char::uppercase), kind = if (NUMBER[l.mode] == m) Kind.STRONG else Kind.OUTLINE, height = 42.dp, on = l.keyboard) { a.quietly("keyboard $m") }
            }
        }
        Rule()
        Way("Lights out", "Screens, keyboard and mouse dark. The laptop stays on and unlocked", l.out) { a.quietly(if (it) "lights out" else "lights on") }
        Way("Only keyboard and mouse", "Dark until you switch them on again", l.dark || l.out) { a.quietly(if (it) "keyboard lights off" else "lights on") }
        Way("Dark at night", l.night?.let { "From ${clock(it.first)} to ${clock(it.second)}" } ?: "From 23:00 to 07:00", l.night != null) { a.quietly(if (it) "keyboard lights off from 23:00 to 7:00" else "dont turn the lights off at night") }
        Btn("My old lights back", Modifier.fillMaxWidth(), Kind.OUTLINE, Draw.AGAIN, on = l.keyboard) { a.quietly("keyboard lights normal") }
        if (l.mouse == "ask") Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(20.dp)).padding(16.dp), Arrangement.spacedBy(6.dp)) {
            T("The mouse needs a permission", weight = 600)
            T("Run this once on the laptop, in LinkAgent's folder, then plug the mouse out and in:", size = 14f, color = Ink.dim)
            T(MOUSE_RULE, size = 13f, color = Ink.soft)
        }
    }
}

private fun clock(m: Int) = "%02d:%02d".format(m / 60, m % 60)

@Composable
private fun Way(name: String, text: String, on: Boolean, set: (Boolean) -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
    Column(Modifier.weight(1f).padding(end = 12.dp)) { T(name, size = 15f, weight = 600); T(text, size = 13f, color = Ink.dim) }
    Switch(on, name, set)
}
