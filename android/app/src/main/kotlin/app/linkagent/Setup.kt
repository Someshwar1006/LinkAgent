package app.linkagent

import android.content.Context
import android.os.PowerManager

/** What only the user can allow. Each is a tap or two, and is not mentioned again once it is done. */
enum class Step(val icon: String, val short: String, val title: String, val text: String) {
    AWAKE(Draw.LINK, "connection", "Stay connected in your pocket", "Lets Android keep the line to the laptop while the phone sleeps"),
    NOTES(Draw.BELL, "notifications", "Phone notifications on the laptop", "Read and answer them there. Android asks for \"notification access\""),
    BLUE(Draw.BLUE, "Bluetooth", "Bluetooth, for when there is no Wi-Fi", "Pairs once with the laptop. This phone's sound can play there too");

    fun missing(c: Context): Boolean = when (this) {
        AWAKE -> !c.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(c.packageName)
        NOTES -> !AlarmListener.allowed(c) || Store.get(c)["notes"] != "1"
        BLUE -> Near.get(c).blue.let { it.adapter != null && !it.paired }
    }
}
