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
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import org.json.JSONObject
import java.io.File
import java.util.UUID

/**
 * Brings this app up to date with the one on the laptop. Android itself makes sure that the new one was signed with the
 * same key, and asks the user the first time.
 */
object Update {
    enum class Stage { READY, GETTING, INSTALLING, ASKING, FAILED, DONE }

    /** What is going on, for its page. */
    var stage by mutableStateOf(Stage.READY)
        private set
    /** How much of it is here, from 0 to 1. */
    var part by mutableFloatStateOf(0f)
        private set
    /** Why the last one did not work. */
    var trouble by mutableStateOf("")
        private set
    val busy get() = stage == Stage.GETTING || stage == Stage.INSTALLING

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

    /**
     * An installation that was begun and never answered would put its old version over a newer one as soon as somebody finds
     * its question. Says whether this is the first start of a new version.
     */
    fun begin(c: Context): Boolean {
        if (stage == Stage.READY && question == null) Laptop.pool.execute { tidy(c) }
        val was = Store.get(c)["version"]?.toLongOrNull()
        val now = mine(c)
        if (was != now) Store.get(c)["version"] = "$now"
        // Those before this one did not write it down, but they knew of what is there.
        val old = was ?: Store.get(c)["app_there"]?.toLongOrNull() ?: return false
        return (was == null || old < now).also { if (it) stage = Stage.DONE }
    }

    private fun tidy(c: Context) {
        val i = c.packageManager.packageInstaller
        for (old in i.mySessions) runCatching { i.abandonSession(old.sessionId) }
    }

    fun start(c: Context) {
        if (busy || stage == Stage.ASKING && again()) return
        question = null; trouble = ""; part = 0f
        stage = Stage.GETTING
        Laptop.pool.execute {
            val f = File(c.cacheDir, "update.apk")
            // As large as this one, more or less. That is enough to see it come.
            val about = File(c.applicationInfo.sourceDir).length().coerceAtLeast(1)
            val eye = Thread { while (stage == Stage.GETTING) { part = maxOf(part, (f.length() / about.toFloat()).coerceAtMost(0.97f)); Thread.sleep(50) } }.apply { isDaemon = true }
            try {
                f.delete()
                eye.start()
                val fd = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_CREATE or ParcelFileDescriptor.MODE_TRUNCATE or ParcelFileDescriptor.MODE_READ_WRITE)
                val r = Laptop.get(c).move("pull", JSONObject().put("t", "pull").put("id", UUID.randomUUID().toString()).put("path", "linkagent:app").put("at", 0), fd.detachFd())
                if (r.getString("state") != "done") return@execute fail(r.optString("msg").ifEmpty { c.getString(R.string.files_far) })
                part = 1f
                // Long enough to be seen.
                Thread.sleep(900)
                stage = Stage.INSTALLING
                // The laptop can do it without any question. This app ends when it does.
                val why = Laptop.get(c).install() ?: return@execute
                Log.i("LinkAgent", "update: the laptop cannot, $why")
                if (!allowed(c)) return@execute fail("Android has to allow LinkAgent to install its own new versions. Tap Try again after that.")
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
        tidy(c)
        val p = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(c.packageName)
            setSize(f.length())
            // From the second time on Android need not ask again.
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        val id = i.createSession(p)
        i.openSession(id).use { s ->
            s.openWrite("app", 0, f.length()).use { out -> f.inputStream().use { it.copyTo(out) }; s.fsync(out) }
            // Android fills in the answer, so it must be able to change this one.
            val back = Intent(c, UpdateReceiver::class.java)
            s.commit(PendingIntent.getBroadcast(c, 70, back, PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0).intentSender)
        }
        // Android sometimes checks it, says it is fine and then never goes on.
        android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
            if (stage == Stage.INSTALLING) { runCatching { i.abandonSession(id) }; fail("Android began to install it and never finished. Try again. With wireless debugging switched on, the laptop can do it alone.") }
        }, 60_000)
    }

    internal fun fail(why: String) {
        Log.w("LinkAgent", "update: $why")
        trouble = why
        stage = Stage.FAILED
    }

    internal fun asks() { stage = Stage.ASKING }

    /** Somebody said no, or has read what is new. */
    fun rest() { question = null; if (!busy) stage = Stage.READY }

    /** For the pictures of the pages. */
    fun pretend(s: Stage, p: Float, why: String = "") { stage = s; part = p; trouble = why }

    /** What this version brings. */
    val NEWS = listOf(
        Triple(Draw.LAPTOP, "A card that knows", "What matters on the laptop, and what to do about it"),
        Triple(Draw.MOON, "Lights out", "Everything dark, the laptop on and unlocked"),
        Triple(Draw.SPARK, "A new welcome", "Setting up is a little show now"),
        Triple(Draw.CHECK, "Payment apps work", "LinkAgent no longer asks for accessibility"),
        Triple(Draw.FILM, "Cinema", "The laptop's videos, played on this phone"),
    )
}

/** Hears from Android how the installation goes. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        when (val s = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION") val ask = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                Update.question = ask
                Update.asks()
                if (!Update.again()) runCatching { c.startActivity(Intent(ask).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onFailure { Update.fail("Android did not show its question. Open LinkAgent and try again.") }
            }
            PackageInstaller.STATUS_SUCCESS -> {}
            PackageInstaller.STATUS_FAILURE_ABORTED -> { Update.question = null; Update.fail("It was not installed. Nothing has changed.") }
            else -> { Update.question = null; Update.fail("Android did not install it ($s). ${i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE).orEmpty()}") }
        }
    }
}

/** A new version from the laptop, from the first tap to what is new in it. */
@Composable
fun UpdatePage(v: View, a: Acts) = Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(20.dp, 8.dp, 20.dp, 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
    val s = Update.stage
    val c = LocalContext.current
    Row(Modifier.fillMaxWidth()) { Round(Draw.CLOSE, "Close", back = Color.Transparent, ink = Ink.dim) { if (!Update.busy) Update.rest(); v.page = Page.MAIN } }
    val done = s == Update.Stage.DONE
    LaunchedEffect(done) { if (done) Feel.done(c) }
    Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) { Parcel(s, Update.part, Modifier.fillMaxHeight().padding(vertical = 8.dp).wrapContentWidth()) }
    AnimatedContent(s, transitionSpec = { (fadeIn(tween(300, 120)) + slideInVertically(tween(360, 80)) { it / 5 }) togetherWith fadeOut(tween(140)) }, label = "stage") { x ->
        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
            T(when (x) {
                Update.Stage.READY -> "A new LinkAgent is ready"
                Update.Stage.GETTING -> "On its way"
                Update.Stage.INSTALLING -> "Back in a few seconds"
                Update.Stage.ASKING -> "Android has a question"
                Update.Stage.FAILED -> "That did not work"
                Update.Stage.DONE -> "LinkAgent is new again"
            }, size = 26f, weight = 650, align = TextAlign.Center)
            if (x == Update.Stage.GETTING) { val p by animateFloatAsState(Update.part * 100, tween(700), label = "part"); Percent(p, 5.dp) }
            else if (x == Update.Stage.DONE) Column(Modifier.fillMaxWidth().padding(vertical = 10.dp), Arrangement.spacedBy(14.dp)) {
                Update.NEWS.forEachIndexed { i, (icon, title, text) ->
                    Row(Modifier.rise(2 + i * 2), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                        Box(Modifier.size(42.dp).background(Ink.button, RoundedCornerShape(14.dp)), Alignment.Center) { Icon(icon, color = Ink.accent) }
                        Column { T(title, size = 16f, weight = 600); T(text, size = 13.5f, color = Ink.dim) }
                    }
                }
            }
            else T(when (x) {
                Update.Stage.READY -> "It comes straight from your laptop. Your chats and settings stay."
                Update.Stage.INSTALLING -> "Android closes the app while it is replaced. That is not a crash. It opens again by itself with what is new."
                Update.Stage.ASKING -> "Tap Update there. Google Play Protect may want to check it first."
                else -> Update.trouble
            }, Modifier.padding(horizontal = 12.dp), size = 15f, color = Ink.dim, align = TextAlign.Center)
            Box(Modifier.padding(top = 10.dp).fillMaxWidth().height(52.dp)) {
                when (x) {
                    Update.Stage.READY -> Btn("Install it", Modifier.fillMaxWidth(), Kind.STRONG, height = 52.dp) { a.update() }
                    Update.Stage.ASKING -> Btn("Show the question", Modifier.fillMaxWidth(), Kind.STRONG, height = 52.dp) { a.update() }
                    Update.Stage.FAILED -> Btn("Try again", Modifier.fillMaxWidth(), Kind.STRONG, height = 52.dp) { a.update() }
                    Update.Stage.DONE -> Btn("Nice", Modifier.fillMaxWidth(), Kind.STRONG, height = 52.dp) { Update.rest(); v.page = Page.MAIN }
                    else -> {}
                }
            }
        }
    }
}
