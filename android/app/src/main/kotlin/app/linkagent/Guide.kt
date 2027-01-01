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
    Release("1.27", "2 January 2027", "Chrome and carbon", listOf(
        "The car dashboard has depth: metal rims, glass, marks on the dials, and arcs that glow in your colour",
        "Pages slide in from the side you called them from",
        "The options show a small dashboard that changes as you choose",
    )),
    Release("1.26.1", "2 January 2027", "Maps in its frame", listOf(
        "The small map fits its frame whichever way round the phone is in its stand",
    )),
    Release("1.26", "2 January 2027", "In the driver's seat", listOf(
        "A car dashboard with its own icon: live gauges from a Bluetooth OBD adapter, for the phone on its stand",
        "Mileage, litres and cost of every trip. Tell it what the pump said, and it learns your car",
        "Every drive is written down on this phone, second by second, and goes to the laptop when you want",
        "Google Maps sits beside the gauges and can grow before a turn. Spotify shows the lyrics",
        "Press next or back twice in the car to change the page",
        "Speed and revs turn red above your limits",
    )),
    Release("1.25", "1 January 2027", "In the chat", listOf(
        "Pictures and sounds you send, either way, are in the chat. Tap a picture to see all of it",
        "Sounds play right there: tap the button, or tap the wave to jump",
    )),
    Release("1.24", "31 December 2026", "Four numbers", listOf(
        "The Laptop page shows CPU, RAM, VRAM and swap",
    )),
    Release("1.23", "31 December 2026", "Who wrote", listOf(
        "In the car and on headphones a good voice says who wrote and in which app. The laptop records the names of your contacts itself",
        "In the car: next reads the message, back mutes it for this ride",
        "Headphones only hear the name and the app, and have their own switch",
    )),
    Release("1.22", "28 December 2026", "A look in the dark", listOf(
        "Show my screen also works in Lights out: the screens come on for the picture and go off again",
        "The Bluetooth card is gone once phone and laptop are paired. It comes back if the pairing is lost",
    )),
    Release("1.21", "27 December 2026", "Only your phone", listOf(
        "The laptop opens apps only from the phone that is paired, also when another one is connected to it",
        "Five minutes after the screensaver the laptop goes dark by itself, with a switch in \u201cBy itself\u201d",
        "In lights out only a key or the mouse wakes the screens, and the keyboard shows a task from its very start")),
    Release("1.20", "27 December 2026", "Kernel log", listOf(
        "On the Laptop page: what your laptop's kernel says, as dmesg shows it, with problems in colour",
        "Search in it, and hold a line to copy it",
        "Go on here takes the video in the browser, also when music plays in Spotify",
        "Downloads in a terminal show how far they are")),
    Release("1.19", "27 December 2026", "In the car", listOf(
        "While this phone plays through your car, LinkAgent speaks up when your laptop has news or somebody writes to you",
        "The car's next button reads it out, previous leaves it for later. The music goes on, only quieter",
        "First it only says who wrote, in case you are not alone",
        "Settings, then \u201cIn the car\u201d: choose your car, or try it without one")),
    Release("1.18", "27 December 2026", "No lights at all", listOf(
        "Hold Lights out for a second choice: no lights at all, not even progress or heat",
        "When something is finished, the dark keyboard goes dark again. Only the heat stays",
        "Asked for its version, the laptop reads it instead of letting the AI guess")),
    Release("1.17", "27 December 2026", "Seen from bed", listOf(
        "Lights out turns the number pad into a thermometer, from blue to purple. Pure red means the graphics card, the SSD or the memory is over your limit",
        "The whole keyboard can glow in one colour when your phone rings, somebody writes, Claude waits, or something failed. Each has its own switch and colour, and all are off at first",
        "Paint your keyboard with a finger, key by key, in any colour",
        "\u201cShow me\u201d plays all signals, so that you can see from where you lie whether you can tell them apart")),
    Release("1.16.1", "27 December 2026", "Knock on wood", listOf(
        "Notifications sound like three knocks on wood. The other sounds are still in Settings")),
    Release("1.16", "27 December 2026", "A new voice", listOf(
        "The laptop's card no longer repeats its own numbers. Swipe it for your next reminder, what is new on the laptop, and something to try",
        "Lights out turns the whole keyboard into a green progress bar while something runs. Its colour and style are yours to choose",
        "A page for the keyboard and the mouse: colours, themes, effects, brightness and pointer speed. It is only there while they are plugged in",
        "Five notification sounds of its own to choose from, in Settings")),
    Release("1.15.1", "26 December 2026", "Paired is paired", listOf(
        "Once paired over Bluetooth, the card says so and has no Pair button any more",
        "Starting the pairing over asks first, and works even if only one of the two forgot the other")),
    Release("1.15", "26 December 2026", "Sound stays home", listOf(
        "A phone app's window on the laptop no longer takes the sound of the whole phone with it",
        "Being paired over Bluetooth no longer moves this phone's music or calls to the laptop. That happens only when you choose it",
        "Soundbridge has \u201cSound back to this phone\u201d, and switching from one direction to the other brings the sound back first",
        "Pairing over Bluetooth has its own card on the Link and Soundbridge pages, with steps, and \u201cPair again\u201d if one of the two forgot the other",
        "The volume and brightness sliders stay where you leave them",
        "What's new goes back to the very first version")),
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
    Release("1.7.1", "26 December 2026", "Quieter dots", listOf("Android's question about an update cannot get lost", "Resting animations use far less battery")),
    Release("1.7", "26 December 2026", "Voice", listOf("Talk to the ball of dots, and touch it", "Sending, answers and quick actions each have their own feel")),
    Release("1.6", "26 December 2026", "Alive", listOf("The ball of dots, the sea for the laptop's load, and the record for music", "The hotspot switch works", "\u201cOpen YouTube on laptop and play something\u201d happens on the laptop")),
    Release("1.5.1", "26 December 2026", "Follows the talk", listOf("The chat follows the answer after a question from another page")),
    Release("1.5", "26 December 2026", "Windows", listOf("A phone app's window on the laptop survives a pulled cable", "Clearer pages for what happens by itself and for downloads")),
    Release("1.4.1", "26 December 2026", "More words", listOf("Understands next week, weekends and more new sentences")),
    Release("1.4", "26 December 2026", "Two minds", listOf("A small AI on the laptop helps when the big one is out of reach", "Soundbridge, calls from the chat, and pings between the devices")),
    Release("1.3.1", "25 December 2026", "Small repairs", listOf("The page of what happens by itself is never empty", "Pages keep their place", "Enter sends")),
    Release("1.3", "25 December 2026", "Together", listOf("The laptop's notifications, inside the app", "The laptop's screen live, and this phone as its touchpad, presenter and pen", "What happens by itself, with a switch for each", "Files of any size that go on where they stopped, and the laptop's folders", "Text from the laptop", "The laptop's wallpaper and its colours", "This phone's sound on the laptop over Bluetooth", "The app updates itself from the laptop")),
    Release("1.2", "25 December 2026", "Pictures arrive", listOf("Pictures from the laptop and the icons of this phone's apps arrive again")),
    Release("1.1", "25 December 2026", "Always there", listOf("Stays connected by itself over the Wi-Fi, the cable or Bluetooth", "The laptop wakes this phone when Android has put the app to sleep", "Buttons, place and volume for every program that plays", "A page with the laptop's screen", "A card with what is left to switch on")),
    Release("1.0", "25 December 2026", "A new app", listOf("New pages for chat, laptop and downloads", "This phone's notifications on the laptop, with answers", "This phone's apps in windows on the laptop", "Headphones shared by both", "Messy typing is understood")),
    Release("0.10", "24 December 2026", "Wide awake", listOf("Stays awake while something rings", "Puts the alarm's volume and the ringer back afterwards", "A safer code scanner")),
    Release("0.9", "24 December 2026", "Clear answers", listOf("A clearer log of what failed, and phones told apart when they have the same name")),
    Release("0.8", "24 December 2026", "Live sound", listOf("This phone's microphone, or the sound of its apps, on the laptop")),
    Release("0.7", "24 December 2026", "Calls", listOf("The laptop shows who calls. Answer, reject, mute or hang up there")),
    Release("0.6", "23 December 2026", "Alarms", listOf("Stop this phone's alarms from the laptop", "Find this phone, and mute it")),
    Release("0.5", "23 December 2026", "Ask and answer", listOf("The laptop asks before it does something risky", "Copy and paste both ways", "Speak instead of typing", "A tile in Quick Settings, and shortcuts", "Files both ways, and sharing to the laptop")),
    Release("0.4", "23 December 2026", "Reminders", listOf("Reminders on both devices, which ring on time without a connection")),
    Release("0.3", "20 December 2026", "From anywhere", listOf("Works away from home", "Wakes up when the laptop has something to say", "A lost phone can be locked out")),
    Release("0.2", "20 December 2026", "The first one", listOf("Pairs with a code, and the laptop does what you write")),
)

/** What can be said, by what it is for. A tap puts it into the message field. */
private class Topic(val icon: String, val color: Color, val name: String, val text: String, val say: List<String>)

private val TOPICS = listOf(
    Topic(Draw.CHAT, Color(0xFFB9A7F5), "Just say it", "Write as you would to a friend. Typing mistakes are fine. If something is risky, it asks first.", listOf("how hot is my laptop", "what did i miss", "open youtube on laptop and play lofi")),
    Topic(Draw.DOWN, Color(0xFF8FD9C4), "Downloads and files", "Paste a link on the Activity page, or ask. With the plus in the chat you send files to the laptop.", listOf("how is my download going", "find the pdf i downloaded yesterday", "shut down when it's done")),
    Topic(Draw.MOON, Color(0xFFB9A7F5), "Lights out", "One switch on the Laptop page. Screens, keyboard and mouse go dark while the laptop stays on and unlocked. Moving the mouse brings everything back. While something runs, the keyboard fills up with green, and the number pad shows how hot the laptop is: pure red is over your limit. Hold the switch for no lights at all. Colours, limits and more signals are on the page Keyboard and mouse. The mouse needs a permission once: run this in the LinkAgent folder on the laptop, then plug the mouse out and in.\n\n$MOUSE_RULE", listOf("lights out", "no lights at all", "lights on", "keyboard sunset", "keyboard progress blue")),
    Topic(Draw.FILM, Color(0xFFFF9E9E), "Cinema", "On the Laptop page. Videos play from the laptop while both are in the same Wi-Fi. Tap twice on a side to jump ten seconds. If a video does not play, open it in another player such as VLC.", listOf("download ubuntu", "download blender")),
    Topic(Draw.BELL, Color(0xFFF0925F), "Pings and agents", "Get told when something ends. Claude and other agents write into the chat themselves.", listOf("tell me when the render is done", "what is claude doing", "is the build done")),
    Topic(Draw.HEAD, Color(0xFFFFB87A), "Music and sound", "Soundbridge on the Laptop page plays the laptop here, or this phone there. If this phone is silent, tap \u201cSound back to this phone\u201d.", listOf("pause spotify", "spotify volume 40", "whats playing")),
    Topic(Draw.SCREEN, Color(0xFF7FD3E6), "Screen and touchpad", "Screen shows the laptop live when it is near, and a picture from far away. Touchpad makes this phone a mouse and keyboard.", listOf("show my screen", "lock my laptop")),
    Topic(Draw.APPS, Color(0xFF93B4FF), "Phone apps on the laptop", "Click an app in LinkAgent's card on the desktop. Wireless debugging has to be on, and the phone unlocked or in a trusted place.", listOf("open whatsapp on my laptop")),
    Topic(Draw.CLIP, Color(0xFFF0A6CA), "Copy and paste", "What you copy on the laptop is here. After copying here, open this app and tap \u201cSend what I copied\u201d. Hold a message to copy it.", listOf("send my clipboard to laptop")),
    Topic(Draw.LINK, Color(0xFF9BE08A), "Links and reels", "In any app tap Share, then LinkAgent. The link comes into the chat with a button to open it on the laptop.", emptyList()),
    Topic(Draw.CLOCK, Color(0xFFF2D27E), "Reminders", "They ring on both devices, also without a connection.", listOf("remind me at 6pm to call home", "show my reminders")),
    Topic(Draw.CAR, Color(0xFF93B4FF), "In the car, on headphones", "Switch it on in Settings. It says who wrote and in which app. In the car, press next to hear the message, or back to mute it for this ride. After eight seconds it leaves you alone.", emptyList()),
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
                    val cell = if (i == 0) 5.5.dp else 3.6.dp
                    for ((n, part) in x.version.split('.').withIndex()) { if (n > 0) Box(Modifier.size(cell * 0.9f).background(color, CircleShape)); Digits(part, cell, color = color) }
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
