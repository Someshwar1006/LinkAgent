package app.linkagent

import android.app.AlarmManager
import android.app.BroadcastOptions
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log

/**
 * Wakes the app when the laptop has something for it. The push itself is empty: it only means "look in the mailbox".
 * It goes through Play Services, which keeps one connection for all apps, so this app needs none of its own.
 * The embedded UnifiedPush library registers with Play Services without a Firebase project or Google's own library.
 */
class PushReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val store = Store.get(c)
        if (i.getStringExtra("token") != store["push_token"]) return
        val done = goAsync()
        Laptop.pool.execute {
            try {
                when (i.action) {
                    "$UP.MESSAGE" -> Laptop.get(c).collect(0)
                    "$UP.NEW_ENDPOINT" -> i.getStringExtra("endpoint")?.let { store["push_endpoint"] = it; report(store) }
                    "$UP.UNREGISTERED" -> { store["push_endpoint"] = null; store["push_reported"] = null }
                    "$UP.REGISTRATION_FAILED" -> Log.w("LinkAgent", "push not available: ${i.getStringExtra("reason")}")
                }
            } catch (e: Exception) {
                Log.w("LinkAgent", "push: $e")
            } finally {
                done.finish()
            }
        }
    }

    companion object {
        private const val UP = "org.unifiedpush.android.connector"

        /** Makes sure this phone has a push address and the relay knows it. Call off the main thread. */
        fun register(c: Context) {
            val store = Store.get(c)
            val relay = store.laptop?.optJSONObject("relay") ?: return
            report(store)
            // Play Services may replace the address, so ask again now and then.
            val last = store["push_asked"]?.toLongOrNull() ?: 0
            if (store["push_endpoint"] != null && System.currentTimeMillis() - last < 7 * 86_400_000L) return
            val key = Relay(store).pushKey(relay)
            val token = store["push_token"] ?: java.util.UUID.randomUUID().toString().also { store["push_token"] = it }
            store["push_asked"] = System.currentTimeMillis().toString()
            val i = Intent("org.unifiedpush.android.distributor.REGISTER").setPackage(c.packageName)
                .putExtra("token", token).putExtra("vapid", key)
                .putExtra("pi", PendingIntent.getBroadcast(c, 0, Intent().setPackage(c.packageName), PendingIntent.FLAG_IMMUTABLE))
            if (Build.VERSION.SDK_INT >= 34) {
                c.sendBroadcast(i, null, BroadcastOptions.makeBasic().setShareIdentityEnabled(true).toBundle())
            } else c.sendBroadcast(i)
        }

        private fun report(store: Store) {
            val relay = store.laptop?.optJSONObject("relay") ?: return
            val endpoint = store["push_endpoint"] ?: return
            val both = "${relay.getString("url")} ${relay.getString("token")} $endpoint".hashCode().toString()
            if (store["push_reported"] == both) return
            Relay(store).reportPush(relay, endpoint)
            store["push_reported"] = both
        }
    }
}

/** Runs shortly after a waiting command expires, so that it does not stay "waiting" unseen. */
class CheckReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val done = goAsync()
        Laptop.pool.execute {
            try {
                Laptop.get(c).collect(0)
            } catch (e: Exception) {
                // Probably no connection. The answer keeps for a day, so ask again later.
                Log.w("LinkAgent", "check: $e")
                if (e !is Relay.Refused && Store.get(c).entries().any { it.waiting }) at(c, System.currentTimeMillis() + 15 * 60_000)
            } finally {
                done.finish()
            }
        }
    }

    companion object {
        fun at(c: Context, time: Long) {
            val p = PendingIntent.getBroadcast(c, 1, Intent(c, CheckReceiver::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            c.getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, time, p)
        }
    }
}

object Notes {
    fun show(c: Context, id: String, title: String, text: String) {
        val m = c.getSystemService(NotificationManager::class.java)
        m.createNotificationChannel(NotificationChannel("laptop", c.getString(R.string.channel), NotificationManager.IMPORTANCE_HIGH))
        val open = PendingIntent.getActivity(c, 2, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(c, "laptop").setSmallIcon(R.drawable.ic_note).setColor(c.getColor(R.color.accent))
            .setContentTitle(title).setContentText(text).setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open).setAutoCancel(true).build()
        m.notify(id, 1, n)
    }
}
