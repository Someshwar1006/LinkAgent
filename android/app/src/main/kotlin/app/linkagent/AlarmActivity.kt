package app.linkagent

import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.sin

/** An alarm that rings, over the lock screen. It closes by itself when the alarm is stopped on the laptop. */
class AlarmActivity : ComponentActivity() {
    override fun onCreate(saved: Bundle?) {
        val dark = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(dark, dark)
        super.onCreate(saved)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val rid = intent.getStringExtra("rid") ?: return finish()
        val due = intent.getLongExtra("due", 0)
        val text = intent.getStringExtra("text").orEmpty()
        setContent {
            LaunchedEffect(rid) { while (Reminders.get(this@AlarmActivity).rings(rid)) delay(400); finish() }
            AlarmPage(text, { after(ReminderReceiver.intent(this, Reminders.SNOOZE, rid, due, text)) }) { after(ReminderReceiver.intent(this, Reminders.DONE, rid, due, text)) }
        }
    }

    private fun after(i: android.content.Intent) { sendBroadcast(i); finish() }
}

@Composable
fun AlarmPage(text: String, snooze: () -> Unit, stop: () -> Unit) = Box(Modifier.fillMaxSize().background(Ink.back)) {
    val time by produceState(LocalTime.now()) { while (true) { delay(1000); value = LocalTime.now() } }
    // A sun that rises, and rings that go out from it.
    Field(33, 66, Modifier.align(Alignment.BottomCenter), color = Color(0xFFFFB87A), unlit = Color(0xFF151830)) { x, y, now ->
        val up = (now * 0.12f).coerceAtMost(1f)
        val d = hypot(x - 16f, y - (43f - 8f * up))
        val sun = if (d < 7.5f) 1f else 0f
        val ring = exp(-((d - 7f - (now * 6f) % 26f) / 1.3f).let { it * it }) * (1f - (now * 6f % 26f) / 26f)
        // It fades where the buttons are.
        maxOf(sun, ring * 0.9f, (0.25f - d * 0.008f) + 0.05f * sin(x * 0.8f + now)) * ((52f - y) / 6f).coerceIn(0f, 1f)
    }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(24.dp, 56.dp, 24.dp, 28.dp), Arrangement.SpaceBetween, Alignment.CenterHorizontally) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(22.dp)) {
            val beat by rememberInfiniteTransition(label = "beat").animateFloat(1f, 1.04f, infiniteRepeatable(tween(520), RepeatMode.Reverse), label = "beat")
            Digits(time.format(DateTimeFormatter.ofPattern("HH:mm")), 11.dp, Modifier.graphicsLayer { scaleX = beat; scaleY = beat })
            T(text.ifEmpty { "Alarm" }, size = 24f, weight = 650, align = TextAlign.Center, lines = 4)
        }
        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            Btn("Stop", Modifier.fillMaxWidth(), Kind.STRONG, height = 68.dp, act = stop)
            Btn("Snooze 10 minutes", Modifier.fillMaxWidth(), height = 56.dp, act = snooze)
            T("Stops on the laptop too", size = 13f, color = Ink.soft)
        }
    }
}
