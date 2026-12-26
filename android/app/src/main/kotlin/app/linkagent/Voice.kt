package app.linkagent

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.spring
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
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** What the fingers feel. Android's own switch for touch feedback turns it off. */
object Feel {
    private fun play(c: Context, e: VibrationEffect) {
        val v = c.getSystemService(Vibrator::class.java) ?: return
        runCatching {
            if (android.os.Build.VERSION.SDK_INT >= 33) v.vibrate(e, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_TOUCH))
            else if (android.provider.Settings.System.getInt(c.contentResolver, "haptic_feedback_enabled", 1) != 0) v.vibrate(e)
        }
    }
    fun tick(c: Context) = play(c, VibrationEffect.createPredefined(VibrationEffect.EFFECT_TICK))
    /** Swells up and lands: something is on its way. */
    fun thunk(c: Context) = play(c, VibrationEffect.createWaveform(longArrayOf(18, 18, 18, 14, 26), intArrayOf(18, 36, 62, 0, 210), -1))
    /** Two light steps up: it is done. */
    fun done(c: Context) = play(c, VibrationEffect.createWaveform(longArrayOf(16, 70, 22), intArrayOf(80, 0, 170), -1))
    /** Two dull ones: it did not work. */
    fun fail(c: Context) = play(c, VibrationEffect.createWaveform(longArrayOf(34, 60, 34), intArrayOf(120, 0, 120), -1))
}

/** Hears one sentence with Android's own speech recognition, and says how loud it is meanwhile. */
open class Hearing(private val c: Context) : RecognitionListener {
    var words by mutableStateOf("")
        protected set
    var on by mutableStateOf(false)
        protected set
    var wrong by mutableStateOf("")
    val level = mutableFloatStateOf(0f)
    /** The whole sentence, once it is over. */
    var over: (String) -> Unit = {}
    private var ear: SpeechRecognizer? = null

    open fun start() {
        stop()
        words = ""; wrong = ""
        if (!possible(c)) { wrong = c.getString(R.string.no_speech); return }
        ear = SpeechRecognizer.createSpeechRecognizer(c).also {
            it.setRecognitionListener(this)
            it.startListening(Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true))
        }
        on = true
    }

    /** Takes what was heard so far as the whole sentence. */
    fun enough() { ear?.stopListening() }

    fun stop() { ear?.destroy(); ear = null; on = false; level.floatValue = 0f }

    private fun best(b: Bundle?) = b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()
    override fun onRmsChanged(db: Float) { level.floatValue = ((db + 1f) / 10f).coerceIn(0f, 1f) }
    override fun onPartialResults(b: Bundle?) { best(b).let { if (it.isNotEmpty()) words = it } }
    override fun onResults(b: Bundle?) { val s = best(b).ifEmpty { words }; stop(); words = s; if (s.isNotEmpty()) over(s) else wrong = NOTHING }
    override fun onError(e: Int) {
        stop()
        wrong = when (e) {
            SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> NOTHING
            SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT, SpeechRecognizer.ERROR_SERVER -> "Speech recognition needs the internet right now."
            SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "Allow the microphone first."
            else -> "That did not work. Tap the microphone to try again."
        }
    }
    override fun onReadyForSpeech(b: Bundle?) { Feel.tick(c) }
    override fun onBeginningOfSpeech() {}
    override fun onBufferReceived(b: ByteArray?) {}
    override fun onEndOfSpeech() { level.floatValue = 0f }
    override fun onEvent(t: Int, b: Bundle?) {}

    companion object {
        const val NOTHING = "I heard nothing. Tap the microphone to try again."
        fun possible(c: Context) = SpeechRecognizer.isRecognitionAvailable(c)
    }
}

/** Talking with it: the ball moves with the voice, the words appear while they are said, and the answer comes right here. */
@Composable
fun VoicePage(t: Talk, v: View, a: Acts, ear: Hearing) = Box(Modifier.fillMaxSize().background(Brush.radialGradient(listOf(androidx.compose.ui.graphics.lerp(Ink.back, Ink.bubble, 0.75f), Ink.back)))) {
    var asked by remember { mutableStateOf(false) }
    // What was there before the question is not its answer.
    var before by remember { mutableStateOf(emptySet<String>()) }
    val answer = if (!asked) null else t.lines.firstOrNull { !it.me && !it.ping && it.id !in before }
    val ready = answer != null && answer.state != "working" && answer.state != "sending"
    DisposableEffect(Unit) {
        ear.over = { before = t.lines.mapTo(HashSet()) { l -> l.id }; asked = true; a.say(it) }
        ear.start()
        onDispose { ear.over = {}; ear.stop() }
    }
    val again = { asked = false; ear.start() }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(24.dp, 8.dp, 24.dp, 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
            Round(Draw.CLOSE, "Close", back = Color(0x66191D33), ink = Ink.soft) { v.page = Page.MAIN }
            Round(Draw.KEYS, "Type instead", back = Color(0x66191D33), ink = Ink.soft) { v.page = Page.MAIN; v.tab = Tab.CHAT; v.type = true }
        }
        Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
            Core(Modifier.widthIn(max = 420.dp).fillMaxWidth().aspectRatio(1f), if (!t.here) Mood.AWAY else if (asked && !ready) Mood.THINK else Mood.IDLE, if (ready) answer?.id else null, 420, true) { ear.level.floatValue }
        }
        Column(Modifier.fillMaxWidth().heightIn(min = 150.dp, max = 300.dp).verticalScroll(rememberScrollState()).semantics { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            if (asked) T(ear.words, size = 15f, color = Ink.dim, align = TextAlign.Center)
            val text = when {
                ear.wrong.isNotEmpty() -> ear.wrong
                ready -> answer?.text.orEmpty()
                asked -> "On it"
                ear.words.isEmpty() -> "I'm listening"
                else -> null
            }
            // The words being said change all the time, so only the rest comes in with a move.
            if (text == null) T(ear.words, size = 26f, weight = 600, align = TextAlign.Center)
            else AnimatedContent(text, transitionSpec = { (fadeIn(tween(260)) + slideInVertically(spring(0.8f, 300f)) { it / 3 }) togetherWith fadeOut(tween(120)) }, label = "said") {
                T(it, size = if (it.length > 90) 17f else 24f, weight = if (it.length > 90) 450 else 600, color = if (ear.wrong.isNotEmpty() || ready && answer?.state == "failed") Ink.bad else Ink.text, align = TextAlign.Center)
            }
            answer?.ask?.takeIf { it.open }?.let { q ->
                q.options.forEachIndexed { i, o -> Btn(o, Modifier.fillMaxWidth(), if (q.options.size == 1) Kind.STRONG else Kind.SOLID) { a.pick(q, i) } }
                Btn("Not now", Modifier.fillMaxWidth(), Kind.PLAIN) { a.pick(q, null) }
            }
        }
        Round(if (ear.on) Draw.SEND else Draw.MIC, if (ear.on) "That is all" else "Say something else", Modifier.padding(top = 16.dp), 68.dp, Ink.accent, Ink.ink) { if (ear.on) ear.enough() else again() }
    }
}
