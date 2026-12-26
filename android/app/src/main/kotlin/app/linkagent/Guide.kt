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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp

class Release(val version: String, val day: String, val name: String, val news: List<String>)

/** What came with each version, the newest first. */
val RELEASES = listOf(
    Release("1.14.1", "26 December 2026", "What the terminal is doing", listOf(
        "Commands on the laptop that take long, such as copying, unpacking and building, show on the Activity page, with how far they are if that can be told. Switch it off under \"By itself\".",
        "When Claude waits for you, the Laptop page and the Activity page say so.",
        "Lights out switches off the mouse's light too.",
    )),
    Release("1.14", "26 December 2026", "The card that knows", listOf(
        "The top of the Laptop page shows what matters most right now: heat and who causes it, a low battery, a full drive, a question, or the program that is open",
        "Its dots turn into a picture of it, and its buttons do something about it. Swipe for the next one",
        "\u201cSave power\u201d and \u201ccool down\u201d make the laptop slower but cooler. \u201cFull power\u201d ends it",
        "On the laptop, write right in the widget. A click beside the line opens the whole conversation")),
    Release("1.13", "26 December 2026", "Hello", listOf("A new first start: a cloud of dots shows what LinkAgent does, scans the code and ticks off what you switch on", "The laptop's keyboard is left alone. All that remains is Lights out")),
    Release("1.12", "26 December 2026", "Lights out", listOf(
        "One switch turns off the screens and the lights of keyboard and mouse. The laptop stays on and unlocked, and moving the mouse brings everything back",
    )),
    Release("1.11", "26 December 2026", "Pay in peace", listOf(
        "The option to press Send in WhatsApp for you is gone. Payment apps such as Google Pay refuse to work while any app has that access",
        "WhatsApp messages open ready to go, and you tap Send",
        "On the laptop: Steam games by name, all Steam downloads on Activity, and the chat with Meta+Space",
    )),
    Release("1.10", "26 December 2026", "Cinema", listOf(
        "The laptop's videos play on the phone, straight from the laptop and without filling the phone. It remembers where you stopped",
        "Magnet links: paste one on the Activity page or in the chat, or tap one in the browser",
        "\u201cDownload ubuntu\u201d asks which version and gets it from its makers",
        "A download that does not fit asks which drive you want it on",
        "YouTube on this phone opens in ReVanced if you have it",
        "While the app is replaced it says that this is no crash",
    )),
    Release("1.9", "26 December 2026", "Lighter", listOf(
        "Moving pictures share one beat and are drawn in one go, so pages scroll more smoothly and use less battery",
        "What is out of sight on the Laptop page rests",
        "Graphics card, drive, fans and how long the laptop is on are now at the top of the Laptop page",
        "Videos, builds and agents at work are at the top of Activity and fill the pool",
        "What's new and How to use, both in Settings",
    )),
    Release("1.8", "26 December 2026", "Colours", listOf(
        "A new version pours from the laptop into the phone",
        "Dot keys on the Laptop page, and a pool that fills with your download",
        "Everybody in the chat has a colour. Claude is orange, the laptop is blue",
        "Agents can put pictures into the chat",
        "Hold a message to copy it",
        "Share a reel or a page to LinkAgent and open it on the laptop",
        "What you copy on the laptop arrives while the app is closed too",
    )),
    Release("1.7", "26 December 2026", "Voice", listOf("Talk to the ball of dots, and touch it", "Sending, answers and quick actions each have their own feel")),
    Release("1.6", "26 December 2026", "Alive", listOf("The ball of dots, the sea for the laptop's load, and the record for music", "The hotspot switch works", "\u201cOpen YouTube on laptop and play something\u201d happens on the laptop")),
    Release("1.5", "26 December 2026", "Windows", listOf("A phone app's window on the laptop survives a pulled cable", "Clearer pages for what happens by itself and for downloads")),
    Release("1.4", "26 December 2026", "Two minds", listOf("A small AI on the laptop helps when the big one is out of reach", "Soundbridge, calls from the chat, and pings between the devices")),
)

/** What can be said, by what it is for. A tap puts it into the message field. */
private class Topic(val icon: String, val color: Color, val name: String, val text: String, val say: List<String>)

private val TOPICS = listOf(
    Topic(Draw.CHAT, Color(0xFFB9A7F5), "Just say it", "Write as you would to a friend. Typing mistakes are fine. If something is risky, it asks first.", listOf("how hot is my laptop", "what did i miss", "open youtube on laptop and play lofi")),
    Topic(Draw.DOWN, Color(0xFF8FD9C4), "Downloads and files", "Paste a link on the Activity page, or ask. With the plus in the chat you send files to the laptop.", listOf("how is my download going", "find the pdf i downloaded yesterday", "shut down when it's done")),
    Topic(Draw.MOON, Color(0xFFB9A7F5), "Lights out", "One switch on the Laptop page. Screens, keyboard and mouse go dark while the laptop stays on and unlocked. Moving the mouse brings everything back. The mouse needs a permission once: run this in the LinkAgent folder on the laptop, then plug the mouse out and in.\n\n$MOUSE_RULE", listOf("lights out", "lights on", "keyboard lights off")),
    Topic(Draw.FILM, Color(0xFFFF9E9E), "Cinema", "On the Laptop page. Videos play from the laptop while both are in the same Wi-Fi. Tap twice on a side to jump ten seconds. If a video does not play, open it in another player such as VLC.", listOf("download ubuntu", "download blender")),
    Topic(Draw.BELL, Color(0xFFF0925F), "Pings and agents", "Get told when something ends. Claude and other agents write into the chat themselves.", listOf("tell me when the render is done", "what is claude doing", "is the build done")),
    Topic(Draw.HEAD, Color(0xFFFFB87A), "Music and sound", "Soundbridge on the Laptop page plays the laptop here, or this phone there.", listOf("pause spotify", "spotify volume 40", "whats playing")),
    Topic(Draw.SCREEN, Color(0xFF7FD3E6), "Screen and touchpad", "Screen shows the laptop live when it is near, and a picture from far away. Touchpad makes this phone a mouse and keyboard.", listOf("show my screen", "lock my laptop")),
    Topic(Draw.APPS, Color(0xFF93B4FF), "Phone apps on the laptop", "Click an app in LinkAgent's card on the desktop. Wireless debugging has to be on, and the phone unlocked or in a trusted place.", listOf("open whatsapp on my laptop")),
    Topic(Draw.CLIP, Color(0xFFF0A6CA), "Copy and paste", "What you copy on the laptop is here. After copying here, open this app and tap \u201cSend what I copied\u201d. Hold a message to copy it.", listOf("send my clipboard to laptop")),
    Topic(Draw.LINK, Color(0xFF9BE08A), "Links and reels", "In any app tap Share, then LinkAgent. The link comes into the chat with a button to open it on the laptop.", emptyList()),
    Topic(Draw.CLOCK, Color(0xFFF2D27E), "Reminders", "They ring on both devices, also without a connection.", listOf("remind me at 6pm to call home", "show my reminders")),
    Topic(Draw.SPARK, Color(0xFF6FE0D2), "Away from home", "It works over mobile data too. The touchpad, the live screen and Soundbridge need the same Wi-Fi.", listOf("hotspot on", "ring my laptop")),
)

@Composable
fun NewsPage(v: View) = LazyColumn(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding(), contentPadding = PaddingValues(20.dp, 0.dp, 20.dp, 24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
    item { Head("What's new", "This is LinkAgent ${RELEASES[0].version}.") { v.page = Page.SETTINGS } }
    itemsIndexed(RELEASES) { i, x ->
        val color = if (i == 0) Ink.accent else Ink.soft
        val shape = RoundedCornerShape(24.dp)
        Column(Modifier.rise(i).fillMaxWidth().background(if (i == 0) lerp(Ink.card, Ink.accent, 0.1f) else Ink.card, shape).border(1.dp, if (i == 0) lerp(Ink.hair, Ink.accent, 0.3f) else Ink.hair, shape).padding(18.dp), Arrangement.spacedBy(14.dp)) {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.Bottom) {
                    val (big, small) = x.version.split('.')
                    val cell = if (i == 0) 5.5.dp else 3.6.dp
                    Digits(big, cell, color = color); Box(Modifier.size(cell * 0.9f).background(color, CircleShape)); Digits(small, cell, color = color)
                }
                Column { T(x.name, Modifier.semantics { heading() }, size = 17f, weight = 650); T(x.day, size = 12.5f, color = Ink.dim) }
            }
            for (n in x.news) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) { Box(Modifier.padding(top = 8.dp).size(6.dp).background(color, CircleShape)); T(n, size = 15f, color = if (i == 0) Ink.text else Ink.soft) }
        }
    }
}

@Composable
fun HelpPage(v: View) = LazyColumn(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding(), contentPadding = PaddingValues(20.dp, 0.dp, 20.dp, 24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
    item { Head("How to use", "Tap a sentence to try it. Nothing is sent until you press send.") { v.page = Page.SETTINGS } }
    itemsIndexed(TOPICS) { i, x ->
        val shape = RoundedCornerShape(24.dp)
        Column(Modifier.rise(i).fillMaxWidth().background(lerp(Ink.card, x.color, 0.07f), shape).border(1.dp, lerp(Ink.hair, x.color, 0.18f), shape).padding(16.dp), Arrangement.spacedBy(12.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(42.dp).background(lerp(Ink.card, x.color, 0.2f), RoundedCornerShape(14.dp)), Alignment.Center) { Icon(x.icon, color = x.color) }
                T(x.name, Modifier.semantics { heading() }, size = 17f, weight = 650)
            }
            T(x.text, size = 14.5f, color = Ink.soft)
            for (s in x.say) Row(Modifier.fillMaxWidth().background(Ink.button, RoundedCornerShape(16.dp)).press("Try: $s", RoundedCornerShape(16.dp)) {
                v.draft = TextFieldValue(s, TextRange(s.length)); v.page = Page.MAIN; v.tab = Tab.CHAT; v.type = true
            }.padding(14.dp, 11.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                T(s, Modifier.weight(1f), size = 15f); Icon(Draw.NEXT, color = x.color, size = 18.dp)
            }
        }
    }
}
