package app.linkagent

import android.Manifest.permission.ANSWER_PHONE_CALLS
import android.Manifest.permission.READ_CALL_LOG
import android.Manifest.permission.READ_CONTACTS
import android.Manifest.permission.READ_PHONE_STATE
import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.net.Uri
import android.provider.ContactsContract
import android.telecom.TelecomManager
import android.telephony.TelephonyManager
import android.util.Log
import java.util.UUID

/**
 * Shows incoming calls on the laptop and lets it answer or end them, if the user allows it. Android gives no ordinary
 * app the sound of a call; for that the laptop has to be the phone's Bluetooth hands-free set.
 */
@Suppress("DEPRECATION") // The replacement is only for the phone's main call app.
class CallReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (i.action != TelephonyManager.ACTION_PHONE_STATE_CHANGED) return
        val app = c.applicationContext
        val store = Store.get(app)
        if (store.laptop == null) return
        // Switched off in the settings. A call that is on already still ends properly.
        if (store["calls"] == "0" && store["call"] == null) return
        when (i.getStringExtra(TelephonyManager.EXTRA_STATE)) {
            TelephonyManager.EXTRA_STATE_RINGING -> {
                // Android sends this twice, first without the number, if this app may see numbers.
                if (allowed(app, READ_CALL_LOG) && !i.hasExtra(TelephonyManager.EXTRA_INCOMING_NUMBER)) return
                // The same call again, or a second one while talking, which only shows on the phone. If the phone was
                // switched off in the middle, the old call must not block new ones forever.
                val now = System.currentTimeMillis()
                val age = now - (store["call_at"]?.toLongOrNull() ?: 0)
                if (store["call"] != null && age < if (store["talking"] == null) 180_000 else 6 * 3_600_000) return
                forget(store)
                store["call_at"] = now.toString()
                val id = UUID.randomUUID().toString()
                val who = who(app, i.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER))
                store["call"] = id
                store["caller"] = who
                Ringing.started(app, id, who, "call", mapOf("answer" to { answer(app) }, "reject" to { end(app) }, "hush" to { hush(app) }))
            }
            TelephonyManager.EXTRA_STATE_OFFHOOK -> {
                // Without an id it is a call made on this phone, which the laptop has no part in.
                val id = store["call"] ?: return
                if (store["talking"] != null) return
                store["talking"] = "$id-on"
                Ringing.ended(app, id, true)
                loud(app)
                Ringing.started(app, "$id-on", store["caller"] ?: "", "talking", mapOf("reject" to { end(app) }))
                if (store["answered"] != null) speaker(app)
            }
            TelephonyManager.EXTRA_STATE_IDLE -> {
                val id = store["call"] ?: return
                Ringing.ended(app, store["talking"] ?: id, true)
                loud(app)
                forget(store)
            }
        }
    }

    companion object {
        val NEEDED = arrayOf(READ_PHONE_STATE, ANSWER_PHONE_CALLS, READ_CALL_LOG, READ_CONTACTS)

        fun allowed(c: Context, p: String) = c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

        /** A call that the laptop asked for begins, so that it can also end it. */
        fun out(c: Context, name: String) {
            val store = Store.get(c)
            forget(store)
            store["call"] = UUID.randomUUID().toString()
            store["caller"] = name
            store["call_at"] = System.currentTimeMillis().toString()
        }

        /** After a restart of the phone no call is left, but its ringer may still be turned down. */
        fun reset(c: Context) { loud(c); forget(Store.get(c)) }

        private fun forget(store: Store) = listOf("call", "caller", "talking", "answered").forEach { store[it] = null }

        private fun who(c: Context, number: String?): String {
            if (number.isNullOrEmpty()) return c.getString(R.string.unknown_caller)
            val name = if (!allowed(c, READ_CONTACTS)) null else runCatching {
                val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number))
                c.contentResolver.query(uri, arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME), null, null, null)?.use {
                    if (it.moveToFirst()) it.getString(0) else null
                }
            }.getOrNull()
            return if (name == null) number else "$name · $number"
        }

        private fun telecom(c: Context) = c.getSystemService(TelecomManager::class.java)
        private fun audio(c: Context) = c.getSystemService(AudioManager::class.java)

        // Without the permission Ringing.run() catches the exception and says what to do.
        @SuppressLint("MissingPermission")
        private fun answer(c: Context) {
            Store.get(c)["answered"] = "1"
            telecom(c).acceptRingingCall()
        }

        @SuppressLint("MissingPermission")
        private fun end(c: Context) {
            if (!telecom(c).endCall()) Ringing.say(c, c.getString(R.string.call_stays))
        }

        /** Vibrate only, until this call is over. */
        private fun hush(c: Context) {
            val store = Store.get(c)
            if (audio(c).ringerMode != AudioManager.RINGER_MODE_NORMAL) return
            if (store["ringer"] == null) store["ringer"] = audio(c).ringerMode.toString()
            audio(c).ringerMode = AudioManager.RINGER_MODE_VIBRATE
        }

        private fun loud(c: Context) {
            val store = Store.get(c)
            store["ringer"]?.toIntOrNull()?.let { runCatching { audio(c).ringerMode = it } }
            store["ringer"] = null
        }

        /** Answered from the laptop, so the phone is probably not at the ear. Not every phone lets an app do this. */
        private fun speaker(c: Context) = Laptop.pool.execute {
            Thread.sleep(1500)
            val a = audio(c)
            val headset = a.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any {
                it.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO || it.type == AudioDeviceInfo.TYPE_WIRED_HEADSET || it.type == AudioDeviceInfo.TYPE_USB_HEADSET
            }
            if (headset) return@execute
            runCatching { a.isSpeakerphoneOn = true }
            Log.i("LinkAgent", "speaker on: ${a.isSpeakerphoneOn}")
            Ringing.say(c, c.getString(if (a.isSpeakerphoneOn) R.string.speaker_on else R.string.speaker_off))
        }
    }
}
