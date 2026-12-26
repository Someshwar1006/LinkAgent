package app.linkagent

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject
import java.io.File
import java.util.UUID

/**
 * Brings this app up to date with the one on the laptop. Android itself makes sure that the new one was signed with the
 * same key, and asks the user the first time.
 */
object Update {
    /** What is going on, for the page. Empty when nothing is. */
    var state by mutableStateOf("")
        private set

    /** The version that the laptop has ready. */
    fun waits(c: Context) = (Store.get(c)["app_there"]?.toLongOrNull() ?: 0) > mine(c)

    fun mine(c: Context) = c.packageManager.getPackageInfo(c.packageName, 0).longVersionCode

    fun allowed(c: Context) = c.packageManager.canRequestPackageInstalls()

    /** Android's own question, as long as it has no answer. */
    internal var question: Intent? = null
    /** Shows it on top of the open app. Null while the app is not on the screen. */
    var show: ((Intent) -> Unit)? = null

    /** Shows Android's question, again if it got lost behind something. False if there is none. */
    fun again(): Boolean {
        val q = question ?: return false
        val s = show ?: return false
        return runCatching { s(q) }.onFailure { question = null }.isSuccess
    }

    fun start(c: Context) {
        if (state.isNotEmpty() || again()) return
        state = "Getting it from the laptop"
        Laptop.pool.execute {
            val f = File(c.cacheDir, "update.apk")
            try {
                val fd = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_CREATE or ParcelFileDescriptor.MODE_TRUNCATE or ParcelFileDescriptor.MODE_READ_WRITE)
                val r = Laptop.get(c).move("pull", JSONObject().put("t", "pull").put("id", UUID.randomUUID().toString()).put("path", "linkagent:app").put("at", 0), fd.detachFd())
                if (r.getString("state") != "done") return@execute fail(r.optString("msg").ifEmpty { c.getString(R.string.files_far) })
                state = "Installing it"
                install(c, f)
            } catch (e: Exception) {
                fail(e.message ?: "$e")
            } finally {
                f.delete()
            }
        }
    }

    private fun install(c: Context, f: File) {
        val i = c.packageManager.packageInstaller
        // One that never got its answer would only be in the way.
        for (old in i.mySessions) runCatching { i.abandonSession(old.sessionId) }
        val p = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(c.packageName)
            setSize(f.length())
            // From the second time on Android need not ask again.
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        i.openSession(i.createSession(p)).use { s ->
            s.openWrite("app", 0, f.length()).use { out -> f.inputStream().use { it.copyTo(out) }; s.fsync(out) }
            // Android fills in the answer, so it must be able to change this one.
            val back = Intent(c, UpdateReceiver::class.java)
            s.commit(PendingIntent.getBroadcast(c, 70, back, PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0).intentSender)
        }
    }

    internal fun fail(why: String) {
        Log.w("LinkAgent", "update: $why")
        state = ""
        trouble = why
    }

    /** Why the last one did not work. */
    var trouble by mutableStateOf("")

    internal fun over() { state = "" }
}

/** Hears from Android how the installation goes. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        when (val s = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION") val ask = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                Update.over()
                Update.question = ask
                if (!Update.again()) runCatching { c.startActivity(Intent(ask).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onFailure { Update.fail("Android did not show its question. Open LinkAgent and try again.") }
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> { Update.question = null; Update.over() }
            else -> { Update.question = null; Update.fail("Android did not install it ($s). ${i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE).orEmpty()}") }
        }
    }
}
