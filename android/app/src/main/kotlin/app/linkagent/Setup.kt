package app.linkagent

import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.os.PowerManager

/**
 * What only the user can allow. Each is a tap or two, and is not mentioned again once it is done.
 * Without those with a [why] LinkAgent does not work as it should, so they are asked for when the app opens.
 */
enum class Step(val icon: String, val short: String, val title: String, val text: String, val why: String = "") {
    NEW(Draw.DOWN, "a new version", "A new version of LinkAgent", "It is ready on the laptop. Android asks before it installs it"),
    AWAKE(Draw.LINK, "connection", "Stay connected in your pocket", "Lets Android keep the line to the laptop while the phone sleeps",
        "This phone stops LinkAgent a few seconds after its screen goes dark, and the laptop loses it. Choose Allow in Android's question, and that ends."),
    SHOW(Draw.BELL, "messages", "Let LinkAgent speak up", "Its notifications are switched off, so reminders and finished downloads stay silent",
        "Notifications from LinkAgent are switched off on this phone. Reminders, finished downloads and messages from the laptop stay silent until you switch them on."),
    NOTES(Draw.CHAT, "notifications", "Phone notifications on the laptop", "Read and answer them there. Android asks for \"notification access\""),
    SPOT(Draw.SPOT, "hotspot", "Hotspot when the Wi-Fi goes", "After a power cut the laptop goes online through this phone, until the Wi-Fi is back. Android asks for \"modify system settings\""),
    BLUE(Draw.BLUE, "Bluetooth", "Bluetooth, for when there is no Wi-Fi", "Pairs once with the laptop. This phone's sound can play there too"),
    TEXT(Draw.SEND, "texts and calls", "Text and call from the laptop", "Say \"text mum I'm late\" or \"call mum\". It always asks before it sends. Needs contacts, SMS and phone"),
    HAND(Draw.CHAT, "WhatsApp by itself", "Send WhatsApp without touching the phone", "Presses Send for you, only for a message you just approved. Switch on \"LinkAgent sends\" in Android's accessibility settings"),
    ALARM(Draw.CLOCK, "alarms", "Alarms on the locked screen", "Lets an alarm from LinkAgent fill the screen when it rings");

    fun missing(c: Context): Boolean = when (this) {
        NEW -> Update.waits(c)
        AWAKE -> !c.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(c.packageName)
        SHOW -> !c.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
        NOTES -> !AlarmListener.allowed(c) || Store.get(c)["notes"] != "1"
        SPOT -> !Hotspot.allowed(c)
        TEXT -> c.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_TELEPHONY) && !People.allowed(c)
        HAND -> People.whats(c) && !Hand.allowed(c)
        ALARM -> Build.VERSION.SDK_INT >= 34 && !c.getSystemService(NotificationManager::class.java).canUseFullScreenIntent()
        BLUE -> Near.get(c).blue.let { it.adapter != null && !it.paired }
    }

    /** Asked for by itself at most once a day. */
    fun due(c: Context): Boolean {
        val now = System.currentTimeMillis()
        if (why.isEmpty() || now - (Store.get(c)["asked_$name"]?.toLongOrNull() ?: 0) < 20 * 3600_000L) return false
        Store.get(c)["asked_$name"] = now.toString()
        return true
    }
}
