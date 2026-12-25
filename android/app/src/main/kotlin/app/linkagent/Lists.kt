package app.linkagent

import android.content.Context
import android.util.Log
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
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
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/** One entry of a list that the laptop and this phone share. */
data class Thing(val id: String, val list: String, val text: String, val done: Boolean = false, val gone: Boolean = false, val at: Long = System.currentTimeMillis()) {
    fun json(): JSONObject = JSONObject().put("id", id).put("list", list).put("text", text).put("done", done).put("gone", gone).put("at", at)
}

/**
 * Notes and lists. All of it is also here, so it works without the laptop. When they meet, the newer version of each
 * entry wins on both sides. How that is decided, and what sentences mean, is the same Rust code as on the laptop.
 */
class Lists private constructor(private val context: Context) {
    private val store = Store.get(context)
    var all by mutableStateOf(read(JSONArray(store["lists"] ?: "[]"))); private set
    /** What the laptop has not heard of. */
    private val new = HashSet((store["lists_new"] ?: "").split(' ').filter { it.isNotEmpty() })

    val names get() = (listOf("shopping", "to do", "notes") + all.filter { !it.gone }.map { it.list }).distinct()

    fun of(list: String): List<Thing> = all.filter { it.list == list && !it.gone }
        .sortedWith(compareBy({ it.done }, { if (list == "notes") -it.at else it.at }))

    fun add(list: String, text: String) = put(Thing(UUID.randomUUID().toString().take(16), list, text.take(1000)))

    fun put(t: Thing) = change(listOf(t.copy(at = maxOf(System.currentTimeMillis(), (all.find { it.id == t.id }?.at ?: 0) + 1))))

    fun clear(list: String, onlyDone: Boolean) = System.currentTimeMillis().let { now -> change(of(list).filter { it.done || !onlyDone }.map { it.copy(gone = true, at = maxOf(now, it.at + 1)) }) }

    private fun change(l: List<Thing>) {
        synchronized(this) {
            val ids = l.map { it.id }.toSet()
            all = all.filter { it.id !in ids } + l
            new += ids
            save()
        }
        sync()
    }

    private fun save() {
        store["lists"] = JSONArray(all.map { it.json() }).toString()
        store["lists_new"] = new.joinToString(" ").ifEmpty { null }
    }

    private fun read(a: JSONArray) = (0 until a.length()).map { a.getJSONObject(it) }
        .map { Thing(it.getString("id"), it.getString("list"), it.getString("text"), it.optBoolean("done"), it.optBoolean("gone"), it.getLong("at")) }

    /** A sentence such as "add milk to my shopping list", done here because the laptop is away. */
    fun say(text: String): Pair<Boolean, String> {
        val r = synchronized(this) {
            val before = all.associateBy { it.id }
            val r = Native.ask("list", "text" to text, "items" to JSONArray(all.map { it.json() }), "now" to System.currentTimeMillis())
            if (r.optBoolean("changed")) {
                all = read(r.getJSONArray("items"))
                new += all.filter { before[it.id] != it }.map { it.id }
                save()
            }
            r
        }
        return r.optBoolean("ok") to r.optString("msg")
    }

    /** The laptop has a newer version of something, or this phone does. */
    fun due(rev: String) = rev != "0" && rev != store["lists_rev"] || new.isNotEmpty()

    @Volatile private var going = false

    fun sync(rev: String? = null) {
        if (store.laptop == null || going) return
        going = true
        Laptop.pool.execute {
            try {
                val sent = synchronized(this) { all.filter { it.id in new } }
                // A message holds about 60 KB.
                val parts = sent.chunked(25).ifEmpty { listOf(emptyList()) }
                val got = JSONArray()
                for ((i, p) in parts.withIndex()) {
                    var from = 0
                    do {
                        val r = Laptop.get(context).lists(JSONArray(p.map { it.json() }), from, i == parts.lastIndex) ?: return@execute
                        val l = r.getJSONArray("items")
                        for (k in 0 until l.length()) got.put(l.getJSONObject(k))
                        from += l.length()
                    } while (r.optBoolean("more") && l.length() > 0)
                }
                synchronized(this) {
                    all = read(Native.ask("merge", "mine" to JSONArray(all.map { it.json() }), "theirs" to got, "now" to System.currentTimeMillis()).getJSONArray("items"))
                    // Not what was changed again meanwhile.
                    for (t in sent) if (all.find { it.id == t.id }?.at == t.at) new -= t.id
                    rev?.let { store["lists_rev"] = it }
                    save()
                }
            } catch (e: Exception) {
                Log.i("LinkAgent", "lists later: $e")
            } finally {
                going = false
            }
        }
    }

    /** Paired with another laptop. */
    @Synchronized fun forget() { store["lists_rev"] = null; new += all.map { it.id }; save() }

    /** Only for pictures of the page. */
    fun pretend(l: List<Thing>) { all = l }

    companion object {
        @Volatile private var one: Lists? = null
        fun get(c: Context): Lists = one ?: synchronized(this) { one ?: Lists(c.applicationContext).also { one = it } }

        fun title(list: String) = when (list) { "shopping" -> "Shopping"; "to do" -> "To do"; "notes" -> "Notes"; else -> list.replaceFirstChar { it.uppercase() } }
    }
}

@Composable
fun ListsPage(v: View) = Column(Modifier.fillMaxSize().background(Ink.back).statusBarsPadding().navigationBarsPadding()) {
    val lists = Lists.get(LocalContext.current)
    val name = v.list
    val things = remember(lists.all, name) { lists.of(name) }
    var undo by remember(name) { mutableStateOf<Thing?>(null) }
    Row(Modifier.fillMaxWidth().padding(8.dp, 14.dp, 20.dp, 0.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        Round(Draw.BACK, "Back", back = Color.Transparent) { v.page = Page.MAIN }
        Column(Modifier.weight(1f)) {
            T("Lists", size = 24f, weight = 650)
            T("Also on the laptop", size = 13f, color = Ink.dim, lines = 1)
        }
        if (things.any { it.done }) Btn("Clear done", kind = Kind.OUTLINE, height = 40.dp) { lists.clear(name, true) }
    }
    LazyRow(Modifier.fillMaxWidth().padding(top = 14.dp), contentPadding = PaddingValues(20.dp, 0.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(lists.names, { it }) { l ->
            val open = lists.all.count { it.list == l && !it.gone && !it.done }
            Btn(Lists.title(l) + if (open > 0) "  $open" else "", kind = if (l == name) Kind.STRONG else Kind.SOLID, height = 42.dp) { v.list = l }
        }
        item { Round(Draw.PLUS, "New list", size = 42.dp) { v.asks.add(Ask("New list", options = listOf("Make it" to {}), field = "Its name, such as films to see", typed = { v.list = it.take(40).lowercase() })) } }
    }
    LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(20.dp, 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (things.isEmpty()) item(key = "none") {
            Column(Modifier.fillMaxWidth().padding(24.dp, 70.dp).animateItem(), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
                Icon(if (name == "notes") Draw.FILE else Draw.CHECK, color = Ink.accent, size = 40.dp)
                T(if (name == "notes") "Nothing noted yet. On the laptop, say \"note: the plumber comes Monday\"." else "Nothing here. On the laptop, say \"add milk to my ${if (name == "to do") "to do" else name} list\".",
                    color = Ink.soft, align = androidx.compose.ui.text.style.TextAlign.Center)
            }
        }
        items(things, { it.id }) { t ->
            val ink by animateColorAsState(if (t.done) Ink.dim else Ink.text, label = "ink")
            Row(Modifier.animateItem().fillMaxWidth().heightIn(min = 56.dp).background(Ink.card, RoundedCornerShape(18.dp)).padding(6.dp, 4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (name != "notes") Box(Modifier.size(48.dp).press(if (t.done) "Not done" else "Done", CircleShape) { lists.put(t.copy(done = !t.done)) }, Alignment.Center) {
                    val back by animateColorAsState(if (t.done) Ink.accent else Color.Transparent, label = "tick")
                    Box(Modifier.size(26.dp).background(back, CircleShape).border(2.dp, if (t.done) Ink.accent else Ink.line, CircleShape), Alignment.Center) { if (t.done) Icon(Draw.CHECK, color = Ink.ink, size = 15.dp) }
                } else Spacer(Modifier.size(12.dp, 1.dp))
                T(t.text, Modifier.weight(1f).padding(vertical = 10.dp), size = 16f, color = ink, strike = t.done)
                Round(Draw.CLOSE, "Remove ${t.text}", size = 44.dp, back = Color.Transparent, ink = Ink.dim) { undo = t; lists.put(t.copy(gone = true)) }
            }
        }
    }
    undo?.let { u ->
        Row(Modifier.fillMaxWidth().padding(20.dp, 0.dp, 20.dp, 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            T("${u.text} is gone.", Modifier.weight(1f), size = 14f, color = Ink.soft, lines = 1)
            Btn("Undo", kind = Kind.OUTLINE, height = 40.dp) { lists.put(u); undo = null }
        }
    }
    var text by remember(name) { mutableStateOf("") }
    val go = { if (text.isNotBlank()) { undo = null; lists.add(name, text.trim()); text = "" } }
    Row(Modifier.fillMaxWidth().imePadding().padding(16.dp, 0.dp, 16.dp, 10.dp).background(Ink.field, RoundedCornerShape(28.dp)).padding(20.dp, 4.dp, 4.dp, 4.dp), verticalAlignment = Alignment.CenterVertically) {
        BasicTextField(text, { text = it }, Modifier.weight(1f).padding(vertical = 12.dp).enter { go() }.semantics { contentDescription = "New entry" }, textStyle = style(), cursorBrush = SolidColor(Ink.accent), maxLines = 5,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { go() }),
            decorationBox = { inner -> Box { if (text.isEmpty()) T(if (name == "notes") "Write a note" else "Add to ${Lists.title(name)}", color = Ink.dim, lines = 1); inner() } })
        Round(Draw.PLUS, "Add", back = if (text.isBlank()) Ink.button else Ink.accent, ink = if (text.isBlank()) Ink.dim else Ink.ink) { go() }
    }
}
