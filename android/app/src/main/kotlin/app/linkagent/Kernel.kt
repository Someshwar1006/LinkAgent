package app.linkagent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

/** One line of the kernel. [level] is 0 to 7, the lower the worse. */
class KernelLine(val level: Int, val at: Long, val text: String, val n: Int)

/** The newest line first. [firewall] lines were left out. */
class KernelLog(val list: List<KernelLine>, val firewall: Int) {
    companion object {
        fun read(o: JSONObject): KernelLog {
            val l = o.getJSONArray("list")
            return KernelLog(List(l.length()) { l.getJSONObject(it).run { KernelLine(getInt("level"), getLong("at"), getString("text"), optInt("n", 1)) } }.reversed(), o.optInt("firewall"))
        }
    }
}

private val RED = Color(0xFFFF8B8B)
private val AMBER = Color(0xFFF2C27E)

@Composable
fun KernelPage(v: View, a: Acts) {
    val c = LocalContext.current
    var all by remember { mutableStateOf(false) }
    var log by remember { mutableStateOf<KernelLog?>(null) }
    var bad by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var find by remember { mutableStateOf("") }
    var again by remember { mutableIntStateOf(0) }
    LaunchedEffect(all, again) {
        busy = true
        val want = all
        a.kernel(all) { l, e -> if (want == all) { busy = false; bad = e; if (l != null) log = l } }
    }
    val words = find.trim()
    val shown = remember(log, words) { log?.list.orEmpty().filter { words.isEmpty() || it.text.contains(words, true) } }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().padding(8.dp, 0.dp, 16.dp, 0.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                val some = log?.list.orEmpty().count { it.level <= 3 }
                Head("Kernel log", if (busy) "Asking the laptop" else if (bad.isNotEmpty()) "Not up to date" else if (some == 0) "No errors since it started" else if (some == 1) "1 error since it started" else "$some errors since it started") { v.page = Page.MAIN }
            }
            if (busy) Ring(Modifier.size(22.dp), true) else Round(Draw.AGAIN, "Read again") { again++ }
        }
        Row(Modifier.fillMaxWidth().padding(20.dp, 8.dp), Arrangement.spacedBy(8.dp)) {
            Btn("Problems", Modifier.weight(1f), if (!all) Kind.STRONG else Kind.SOLID, height = 42.dp) { all = false }
            Btn("Everything", Modifier.weight(1f), if (all) Kind.STRONG else Kind.SOLID, height = 42.dp) { all = true }
        }
        val shape = RoundedCornerShape(16.dp)
        Row(Modifier.fillMaxWidth().padding(20.dp, 4.dp).background(Ink.card, shape).border(1.dp, Ink.hair, shape).padding(14.dp, 11.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Icon(Draw.FIND, color = Ink.dim, size = 18.dp)
            Box(Modifier.weight(1f)) {
                if (find.isEmpty()) T("Search, such as usb or wifi", size = 15f, color = Ink.dim)
                BasicTextField(find, { find = it }, Modifier.fillMaxWidth().semantics { contentDescription = "Search in the log" }, singleLine = true, textStyle = TextStyle(color = Ink.text, fontSize = 15.sp), cursorBrush = SolidColor(Ink.accent))
            }
            if (find.isNotEmpty()) Icon(Draw.CLOSE, Modifier.press("Clear", CircleShape) { find = "" }, color = Ink.dim, size = 18.dp)
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(12.dp, 8.dp, 12.dp, 20.dp)) {
            if (bad.isNotEmpty()) item { T(bad, Modifier.fillMaxWidth().padding(20.dp), size = 15f, color = Ink.soft, align = TextAlign.Center) }
            else if (shown.isEmpty() && log != null && !busy) item { T(if (words.isEmpty()) "Nothing to worry about." else "Nothing with \u201c$words\u201d in it.", Modifier.fillMaxWidth().padding(top = 50.dp), color = Ink.dim, align = TextAlign.Center) }
            items(shown) { x ->
                val color = if (x.level <= 3) RED else if (x.level == 4) AMBER else Ink.line
                Row(Modifier.fillMaxWidth().press(null, RoundedCornerShape(12.dp), held = "Copy", hold = {
                    c.getSystemService(android.content.ClipboardManager::class.java).setPrimaryClip(android.content.ClipData.newPlainText("LinkAgent", x.text))
                    android.widget.Toast.makeText(c, "Copied", android.widget.Toast.LENGTH_SHORT).show()
                }) {}.padding(8.dp, 7.dp), Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.padding(top = 3.dp).width(3.dp).height(30.dp).background(color, CircleShape))
                    Column(Modifier.weight(1f)) {
                        T(clock(x.at) + if (x.n > 1) ", ${x.n} times" else "", size = 12f, color = Ink.dim)
                        BasicText(x.text, style = TextStyle(color = if (x.level <= 4) Ink.text else Ink.soft, fontSize = 12.5.sp, lineHeight = 17.sp, fontFamily = FontFamily.Monospace))
                    }
                }
            }
            val n = log?.firewall ?: 0
            if (n > 0 && !busy) item { T("$n lines of the firewall are left out.", Modifier.fillMaxWidth().padding(16.dp), size = 13f, color = Ink.dim, align = TextAlign.Center) }
        }
    }
}
