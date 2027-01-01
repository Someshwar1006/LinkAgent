package app.linkagent

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import android.graphics.Typeface
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Bundle
import android.os.SystemClock
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin

/** The pages, in the order of the car's next button. Maps is not drawn here: it is the real app. */
enum class Side { GAUGES, MUSIC, MAP, TRIP, ALL }

val ACCENTS = mapOf("Red" to (0xFFFF3B30.toInt() to 0xFFFF8A3D.toInt()), "Blue" to (0xFF2F7BFF.toInt() to 0xFF45D5FF.toInt()), "Green" to (0xFF1FBF6B.toInt() to 0xFFB4F04A.toInt()),
    "Violet" to (0xFF8B5CFF.toInt() to 0xFFFF7AD9.toInt()), "White" to (0xFFB9BCC6.toInt() to 0xFFFFFFFF.toInt()))

/** How high a dial may go before it turns red. */
class Limits(val speed: Float, val rpm: Float, val coolant: Float) {
    fun of(g: Gauge) = when (g) { Gauge.SPEED, Gauge.GPS -> speed; Gauge.RPM -> rpm; Gauge.COOLANT -> coolant; else -> Float.MAX_VALUE }
    fun over(g: Gauge, v: Float) = v > of(g)
}

fun inWords(g: Gauge, v: Float): String = if (v.isNaN()) "–" else if (g == Gauge.RPM) "%.1f".format(v / 1000) else if (g.most >= 10_000) "%.0f".format(v) else "%.${g.digits}f".format(v)

/** All of it is one picture. What never changes is drawn once, and it only draws again when a number moved. */
class DashView(c: Context, private val music: Music, private val value: (Gauge) -> Float = Ride::face) : View(c) {
    private val w = 2280f
    private val h = 1080f
    private val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val bold = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { runCatching { typeface = c.resources.getFont(R.font.ui); fontVariationSettings = "'wght' 650" }.onFailure { typeface = Typeface.DEFAULT_BOLD } }
    private val soft = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { runCatching { typeface = c.resources.getFont(R.font.ui); fontVariationSettings = "'wght' 500" } }
    private val shown = FloatArray(Gauge.entries.size)
    private val metal = intArrayOf(0xFFF5F5F7.toInt(), 0xFF77777D.toInt(), 0xFF3C3C40.toInt(), 0xFFD5D5DA.toInt(), 0xFF55555B.toInt())
    private var still: Bitmap? = null
    private var stillFor: Side? = null
    private var drawn = 0L
    /** How far the camera hole pushes Maps' small window to the left, when it is on that side. The rest makes room. */
    var hole = 0f
        set(v) { if (v != field) { field = v; still = null } }
    private val squeeze get() = 1 - hole / 1900

    private inline fun left(c: Canvas, f: () -> Unit) { c.save(); c.scale(squeeze, squeeze, 0f, h / 2); f(); c.restore() }
    private inline fun right(c: Canvas, f: () -> Unit) { c.save(); c.translate(-hole, 0f); f(); c.restore() }

    var side = Side.GAUGES
        set(v) { if (v != field) { way = if ((v.ordinal - field.ordinal).mod(Side.entries.size) <= 2) 1 else -1; field = v; still = null; turned = SystemClock.uptimeMillis(); invalidate() } }
    private var turned = 0L
    private var way = 1
    private var began = 0L
    private var big = Opt.BIG.gauges(c)
    private var small = Opt.SMALL.gauges(c)
    private var tiles = Opt.TILES.gauges(c)
    private var accent = ACCENTS[Opt.COLOUR.get(c)] ?: ACCENTS.getValue("Red")
    var limits = Limits(120f, 3000f, 105f); private set
    private var blink = true
    private var force = true
    private var song = true
    private var mail = true
    private var price = 0.0
    private var gx = 0f
    private var gy = 0f
    var tap: (String) -> Unit = {}
    /** Fixed moments, for pictures of this page. */
    var frozen: Long? = null

    fun settings() {
        big = Opt.BIG.gauges(context); small = Opt.SMALL.gauges(context); tiles = Opt.TILES.gauges(context)
        accent = ACCENTS[Opt.COLOUR.get(context)] ?: ACCENTS.getValue("Red")
        limits = Limits(Opt.FAST.num(context).toFloat(), Opt.REV.num(context).toFloat(), Opt.HOT.num(context).toFloat())
        blink = Opt.BLINK.on(context); force = Opt.GFORCE.on(context); song = Opt.SONG.on(context); mail = Opt.MAIL.on(context); price = Opt.PRICE.num(context)
        still = null; invalidate()
    }

    /** All needles go round once, as in a real car. */
    fun intro() { began = now(); invalidate() }
    private fun now() = frozen ?: SystemClock.uptimeMillis()

    fun push(x: Float, y: Float) { gx += (x - gx) * 0.2f; gy += (y - gy) * 0.2f }

    override fun onSizeChanged(a: Int, b: Int, c: Int, d: Int) { still = null }

    // ---- Pieces ----

    private fun text(c: Canvas, s: String, x: Float, y: Float, size: Float, colour: Int = Color.WHITE, strong: Boolean = true, align: Paint.Align = Paint.Align.CENTER) {
        val t = if (strong) bold else soft
        t.color = colour; t.textSize = size; t.textAlign = align
        c.drawText(s, x, y, t)
    }

    /** Words that may need more than one line. Says where they end. */
    private fun words(c: Canvas, s: String, x: Float, y: Float, size: Float, width: Float, lines: Int, colour: Int = Color.WHITE, strong: Boolean = true): Float {
        val t = if (strong) bold else soft
        t.color = colour; t.textSize = size; t.textAlign = Paint.Align.LEFT
        val l = StaticLayout.Builder.obtain(s, 0, s.length, t, width.toInt()).setMaxLines(lines).setEllipsize(TextUtils.TruncateAt.END).setAlignment(Layout.Alignment.ALIGN_NORMAL).build()
        c.save(); c.translate(x, y); l.draw(c); c.restore()
        return y + l.height
    }

    private fun box(c: Canvas, r: RectF, round: Float = 22f) {
        p.color = 0x66000000; c.drawRoundRect(r.left - 2, r.top + 4, r.right + 2, r.bottom + 8, round, round, p)
        p.shader = LinearGradient(0f, r.top, 0f, r.bottom, intArrayOf(0xFF2A2A30.toInt(), 0xFF17171B.toInt(), 0xFF0E0E11.toInt()), floatArrayOf(0f, 0.45f, 1f), Shader.TileMode.CLAMP); c.drawRoundRect(r, round, round, p)
        // Light from above catches the upper edge.
        p.style = Paint.Style.STROKE; p.strokeWidth = 2.5f; p.shader = LinearGradient(0f, r.top, 0f, r.bottom, 0xFF6A6A74.toInt(), 0xFF1C1C20.toInt(), Shader.TileMode.CLAMP); c.drawRoundRect(r, round, round, p); p.style = Paint.Style.FILL; p.shader = null
    }

    private fun ring(c: Canvas, x: Float, y: Float, r: Float) {
        p.shader = RadialGradient(x, y + r * 0.05f, r * 1.1f, intArrayOf(0xCC000000.toInt(), 0xCC000000.toInt(), 0), floatArrayOf(0f, 0.9f, 1f), Shader.TileMode.CLAMP); c.drawCircle(x, y + r * 0.05f, r * 1.1f, p)
        // A bright edge, a dark groove, and a second edge lit from the other side.
        p.shader = SweepGradient(x, y, intArrayOf(0xFF8A8A92.toInt(), 0xFF2E2E33.toInt(), 0xFF6C6C74.toInt(), 0xFF3A3A40.toInt(), 0xFFF7F7FA.toInt(), 0xFF9C9CA4.toInt(), 0xFF3A3A40.toInt(), 0xFFE6E6EA.toInt(), 0xFF8A8A92.toInt()), null); c.drawCircle(x, y, r, p)
        p.shader = null; p.color = 0xFF050506.toInt(); c.drawCircle(x, y, r * 0.955f, p)
        p.shader = LinearGradient(x, y - r, x, y + r, 0xFF1A1A1E.toInt(), 0xFF8C8C96.toInt(), Shader.TileMode.CLAMP); c.drawCircle(x, y, r * 0.94f, p)
        p.shader = RadialGradient(x, y - r * 0.15f, r * 1.05f, intArrayOf(0xFF2B2B31.toInt(), 0xFF141417.toInt(), 0xFF050506.toInt()), floatArrayOf(0f, 0.55f, 1f), Shader.TileMode.CLAMP); c.drawCircle(x, y, r * 0.925f, p); p.shader = null
    }

    /** Glass over the upper half. */
    private fun glass(c: Canvas, x: Float, y: Float, r: Float) {
        c.save(); c.clipPath(Path().apply { addCircle(x, y, r * 0.925f, Path.Direction.CW) })
        p.shader = LinearGradient(x, y - r, x, y + r * 0.05f, 0x30FFFFFF, 0x05FFFFFF, Shader.TileMode.CLAMP); c.drawOval(RectF(x - r * 1.15f, y - r * 1.5f, x + r * 1.15f, y - r * 0.12f), p); p.shader = null
        c.restore()
    }

    private fun part(g: Gauge, v: Float) = ((v - g.least) / (g.most - g.least)).coerceIn(0f, 1f)
    private val arc = RectF()

    private fun plate(c: Canvas, g: Gauge, x: Float, y: Float, r: Float) {
        ring(c, x, y, r)
        val a = r * 0.78f
        arc.set(x - a, y - a, x + a, y + a)
        p.style = Paint.Style.STROKE; p.strokeWidth = r * 0.11f; p.strokeCap = Paint.Cap.ROUND
        p.color = 0xFF2B2B30.toInt(); c.drawArc(arc, FROM, ROUND, false, p)
        val lim = limits.of(g)
        if (lim < g.most) { p.strokeCap = Paint.Cap.BUTT; p.color = 0xFF641A17.toInt(); val q = part(g, lim); c.drawArc(arc, FROM + ROUND * q, ROUND * (1 - q), false, p) }
        // Marks like on a real dial, every fifth one longer.
        val marks = if (r > 200) 40 else 20
        for (i in 0..marks) {
            val t = (FROM + ROUND * i / marks) * PI.toFloat() / 180
            val long = i % (marks / 4) == 0
            val hot = g.least + (g.most - g.least) * i / marks >= lim
            p.strokeWidth = r * (if (long) 0.014f else 0.008f); p.color = if (hot) 0xFFFF5A4E.toInt() else if (long) 0xFFE4E4EA.toInt() else 0xFF70707A.toInt()
            val a0 = r * 0.7f; val a1 = r * (if (long) 0.635f else 0.67f)
            c.drawLine(x + cos(t) * a0, y + sin(t) * a0, x + cos(t) * a1, y + sin(t) * a1, p)
        }
        p.style = Paint.Style.FILL
        if (r > 200) for (i in 0..4) {
            val t = (FROM + ROUND * i / 4) * PI.toFloat() / 180
            val v = g.least + (g.most - g.least) * i / 4
            text(c, if (g == Gauge.RPM) "%.1f".format(v / 1000) else "%.0f".format(v), x + cos(t) * r * 0.54f, y + sin(t) * r * 0.54f + r * 0.03f, r * 0.08f, 0xFFA4A4AE.toInt())
        }
        val small = r < 200
        text(c, if (g == Gauge.RPM) "x1000" else g.unit, x, y + r * (if (small) 0.36f else 0.3f), r * (if (small) 0.17f else 0.13f), 0xFF9C9CA4.toInt(), false)
        text(c, g.label.uppercase(), x, y + r * (if (small) 0.68f else 0.72f), r * (if (small) 0.15f else 0.1f), accent.second)
        glass(c, x, y, r)
    }

    /** [go] 0 to 1 while the needles go round, otherwise below 0. */
    private fun needle(c: Canvas, g: Gauge, x: Float, y: Float, r: Float, go: Float, lit: Boolean) {
        val v = shown[g.ordinal]
        val real = value(g)
        val q = if (go >= 0) go else if (real.isNaN()) 0f else part(g, v)
        val red = go < 0 && limits.over(g, real)
        if (red) {
            // Blinking, or steady for those who chose so.
            p.color = if (lit) 0xFFD01810.toInt() else 0xFF3A0A08.toInt(); c.drawCircle(x, y, r * 0.945f, p)
            p.style = Paint.Style.STROKE; p.strokeWidth = r * 0.06f; p.color = if (lit) 0xFFFF6A5E.toInt() else 0xFF7A1A14.toInt(); c.drawCircle(x, y, r * 0.97f, p); p.style = Paint.Style.FILL
            text(c, if (g == Gauge.RPM) "x1000" else g.unit, x, y + r * (if (r < 200) 0.36f else 0.3f), r * 0.15f, Color.WHITE, false)
            text(c, g.label.uppercase(), x, y + r * 0.7f, r * 0.12f)
        }
        val a = r * 0.78f
        arc.set(x - a, y - a, x + a, y + a)
        if (q > 0.002f) {
            p.style = Paint.Style.STROKE; p.strokeWidth = r * 0.11f; p.strokeCap = Paint.Cap.ROUND
            // The light of the arc falls on the dial around it.
            if (!red) for ((m, al) in GLOW) { p.strokeWidth = r * m; p.color = accent.first; p.alpha = al; c.drawArc(arc, FROM, ROUND * q, false, p) }
            p.alpha = 255; p.strokeWidth = r * 0.11f
            if (red) p.color = Color.WHITE else p.shader = SweepGradient(x, y, intArrayOf(accent.first, accent.second, accent.first), floatArrayOf(0f, ROUND / 360, 1f)).apply { setLocalMatrix(Matrix().apply { setRotate(FROM - 8, x, y) }) }
            c.drawArc(arc, FROM, ROUND * q, false, p)
            p.shader = null; p.style = Paint.Style.FILL
        }
        val t = (FROM + ROUND * q) * PI.toFloat() / 180
        p.color = if (red) Color.WHITE else accent.second; p.alpha = 70; c.drawCircle(x + cos(t) * a, y + sin(t) * a, r * 0.13f, p); p.alpha = 255
        p.color = Color.WHITE; c.drawCircle(x + cos(t) * a, y + sin(t) * a, r * 0.07f, p)
        val s = if (go >= 0) inWords(g, g.least + (g.most - g.least) * go) else if (real.isNaN()) "–" else inWords(g, v)
        text(c, s, x, y + r * 0.13f, r * (if (r < 200) 0.46f else if (s.length > 4) 0.3f else if (s.length > 3) 0.36f else 0.44f))
    }

    private fun tile(c: Canvas, g: Gauge, r: RectF, still: Boolean) {
        if (still) { box(c, r); text(c, g.label.uppercase(), r.centerX(), r.top + r.height() * 0.25f, r.height() * 0.15f, accent.second); return }
        val v = value(g)
        if (limits.over(g, v)) { p.color = 0xFFB51A12.toInt(); c.drawRoundRect(r, 22f, 22f, p) }
        p.color = 0xFF2A2A30.toInt(); c.drawRoundRect(r.left + 22, r.bottom - 11, r.right - 22, r.bottom - 6, 3f, 3f, p)
        if (!v.isNaN()) { p.color = accent.second; c.drawRoundRect(r.left + 22, r.bottom - 11, r.left + 22 + (r.width() - 44) * part(g, shown[g.ordinal]), r.bottom - 6, 3f, 3f, p) }
        text(c, if (v.isNaN()) "–" else inWords(g, shown[g.ordinal]), r.centerX(), r.top + r.height() * 0.6f, r.height() * 0.36f)
        text(c, if (g == Gauge.RPM) "x1000" else g.unit, r.centerX(), r.top + r.height() * 0.81f, r.height() * 0.16f, 0xFF9C9CA4.toInt(), false)
    }

    private fun tileAt(i: Int) = RectF(1329f + i % 2 * 251, 330f + i / 2 * 145, 1565f + i % 2 * 251, 460f + i / 2 * 145)
    private fun allAt(i: Int) = RectF(60f + i % 6 * 298, 160f + i / 6 * 205, 340f + i % 6 * 298, 350f + i / 6 * 205)
    private val frame = RectF(1888f, 575f, 2252f, 1052f)
    private val songAt = RectF(1329f, 785f, 1816f, 900f)

    /** What never changes on this page. */
    private fun back(c: Canvas) {
        c.drawColor(0xFF070708.toInt())
        // Carbon: two threads over and under each other.
        val weave = Bitmap.createBitmap(12, 12, Bitmap.Config.ARGB_8888).also { b -> for (i in 0 until 12) for (j in 0 until 12) { val over = (i / 6 + j / 6) % 2 == 0; val n = 9 + (if (over) j % 6 else i % 6) * 3; b.setPixel(i, j, Color.rgb(n, n, n + 1)) } }
        p.shader = BitmapShader(weave, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT); c.drawRect(0f, 0f, w, h, p)
        p.shader = RadialGradient(w / 2, h / 2, w * 0.62f, 0x00000000, 0xE6000000.toInt(), Shader.TileMode.CLAMP); c.drawRect(0f, 0f, w, h, p)
        // A little of the chosen colour, as from lamps under the dashboard.
        for (x in listOf(660f, 1990f)) { p.shader = RadialGradient(x, h + 60, 900f, accent.first and 0xFFFFFF or 0x38000000, accent.first and 0xFFFFFF, Shader.TileMode.CLAMP); c.drawRect(0f, 0f, w, h, p) }
        p.shader = null
        left(c) { when (side) {
            Side.GAUGES -> {
                small.forEachIndexed { i, g -> plate(c, g, 167f + i * 316, 160f, 137f) }
                big.forEachIndexed { i, g -> plate(c, g, 335f + i * 655, 655f, 312f) }
                tiles.forEachIndexed { i, g -> tile(c, g, tileAt(i), true) }
                box(c, songAt)
            }
            Side.ALL -> Gauge.entries.forEachIndexed { i, g -> if (i < 24) tile(c, g, allAt(i), true) }
            else -> {}
        } }
        right(c) { if (side != Side.GAUGES) plate(c, Gauge.SPEED, 2070f, 293f, 205f)
        else { ring(c, 2070f, 293f, 205f); if (force) { p.style = Paint.Style.STROKE; p.strokeWidth = 2f; p.color = 0xFF3A3A40.toInt(); for (r in listOf(60f, 120f, 172f)) c.drawCircle(2070f, 293f, r, p); c.drawLine(1898f, 293f, 2242f, 293f, p); c.drawLine(2070f, 121f, 2070f, 465f, p); p.style = Paint.Style.FILL }; glass(c, 2070f, 293f, 205f) }
        p.style = Paint.Style.STROKE; p.strokeWidth = 10f; p.shader = LinearGradient(frame.left, frame.top, frame.right, frame.bottom, metal, null, Shader.TileMode.CLAMP); c.drawRoundRect(frame, 16f, 16f, p); p.shader = null; p.style = Paint.Style.FILL }
    }

    override fun onDraw(c: Canvas) {
        val t = now()
        val k = min(width / w, height / h)
        if (k <= 0) return
        if (frozen == null) hole = (rootWindowInsets?.displayCutout?.safeInsetRight ?: 0) / k
        c.drawColor(0xFF070708.toInt())
        c.save()
        c.translate((width - w * k) / 2, (height - h * k) / 2)
        c.scale(k, k)
        // The needles follow instead of jumping.
        val ease = if (drawn == 0L || frozen != null) 1f else 1 - exp(-(t - drawn) / 160f)
        drawn = t
        var moves = false
        for (g in Gauge.entries) { val v = value(g); if (!v.isNaN()) { val d = v - shown[g.ordinal]; shown[g.ordinal] += d * ease; if (abs(d) > (g.most - g.least) * 0.004f) moves = true } }
        val age = (t - began) / 1000f
        val plays = began > 0 && age < LONG
        val s = still?.takeIf { stillFor == side } ?: Bitmap.createBitmap(maxOf(1, (w * k).toInt()), maxOf(1, (h * k).toInt()), Bitmap.Config.ARGB_8888).also { b -> val q = Canvas(b); q.scale(k, k); back(q); still = b; stillFor = side }
        val rise = if (plays) ((age - 0.25f) / 0.5f).coerceIn(0f, 1f) else 1f
        p.alpha = (rise * 255).toInt(); c.drawBitmap(s, null, RectF(0f, 0f, w, h), p); p.alpha = 255
        val lit = !blink || t % 500 < 250
        val turn = if (frozen != null) 1f else ((SystemClock.uptimeMillis() - turned) / 320f).coerceIn(0f, 1f)
        if (turn < 1f) {
            // The new page comes from the side it was called from, the map's corner stays where it is.
            val edge = 1870 - hole
            val e = (1 - turn) * (1 - turn) * (1 - turn)
            c.save(); c.clipRect(0f, 0f, edge, h); c.drawColor(0xFF070708.toInt()); c.translate(e * 260 * way, 0f); c.drawBitmap(s, null, RectF(0f, 0f, w, h), p); page(c, -1f, lit, t); c.restore()
            p.color = 0xFF070708.toInt(); p.alpha = (e * 255).toInt(); c.drawRect(0f, 0f, edge, h, p); p.alpha = 255
            c.save(); c.clipRect(edge, 0f, w, h); page(c, -1f, lit, t); c.restore()
        } else if (rise >= 1f || !plays) {
            val go = if (plays) { val x = ((age - 0.8f) / 1.5f).coerceIn(0f, 1f); if (age > 2.3f) -1f else sin(x * PI.toFloat()).let { it * it * (3 - 2 * it) }.coerceIn(0f, 1f) } else -1f
            page(c, go, lit, t)
        }
        if (plays) opening(c, age)
        c.restore()
        if (frozen != null || !isAttachedToWindow) return
        val red = Gauge.entries.any { limits.over(it, value(it)) }
        postInvalidateDelayed(if (plays || t - turned < 400) 0 else if (moves) 50 else if (red && blink) 120 else if (side == Side.GAUGES && force || music.plays && side == Side.MUSIC) 100 else 300)
    }

    /** Light runs around each ring, one after the other, and then across the whole dashboard. */
    private fun opening(c: Canvas, age: Float) {
        val l = if (side == Side.GAUGES) small.indices.map { Triple(167f + it * 316, 160f, 137f) } + big.indices.map { Triple(335f + it * 655, 655f, 312f) } + Triple(2070f, 293f, 205f) else listOf(Triple(2070f, 293f, 205f))
        p.style = Paint.Style.STROKE; p.strokeCap = Paint.Cap.ROUND
        l.forEachIndexed { i, (ox, oy, or) ->
            val far = ox > 1870
            val x = if (far) ox - hole else ox * squeeze
            val y = if (far) oy else h / 2 + (oy - h / 2) * squeeze
            val r = if (far) or else or * squeeze
            val q = ((age - i * 0.07f) / 0.75f).coerceIn(0f, 1f)
            val out = 1 - ((age - 0.9f - i * 0.05f) / 0.5f).coerceIn(0f, 1f)
            if (q > 0 && out > 0) {
                arc.set(x - r * 0.97f, y - r * 0.97f, x + r * 0.97f, y + r * 0.97f)
                val e = 1 - (1 - q) * (1 - q)
                for ((width, a) in listOf(0.16f to 50, 0.055f to 255)) { p.strokeWidth = r * width; p.color = accent.second; p.alpha = (a * out).toInt(); c.drawArc(arc, -90f, 360 * e, false, p) }
            }
        }
        p.style = Paint.Style.FILL; p.alpha = 255
        val x = ((age - 0.9f) / 0.9f)
        if (x in 0f..1f) {
            val m = -300 + x * (w + 600)
            p.shader = LinearGradient(m - 260, 0f, m + 260, 140f, intArrayOf(0x00FFFFFF, 0x33FFFFFF, 0x00FFFFFF), null, Shader.TileMode.CLAMP); c.drawRect(0f, 0f, w, h, p); p.shader = null
        }
    }

    private fun page(c: Canvas, go: Float, lit: Boolean, t: Long) {
        left(c) { when (side) {
            Side.GAUGES, Side.MAP -> {
                small.forEachIndexed { i, g -> needle(c, g, 167f + i * 316, 160f, 137f, go, lit) }
                big.forEachIndexed { i, g -> needle(c, g, 335f + i * 655, 655f, 312f, go, lit) }
                tiles.forEachIndexed { i, g -> tile(c, g, tileAt(i), false) }
                head(c)
                songCard(c)
                if (song && music.there && SystemClock.elapsedRealtime() - music.since < 5000 && go < 0) newSong(c)
            }
            Side.MUSIC -> lyrics(c)
            Side.TRIP -> trip(c)
            Side.ALL -> { text(c, "EVERYTHING", 60f, 100f, 44f, accent.second, align = Paint.Align.LEFT); Gauge.entries.forEachIndexed { i, g -> if (i < 24) tile(c, g, allAt(i), false) } }
        } }
        right(c) {
            if (side == Side.GAUGES || side == Side.MAP) {
                if (force) { p.color = accent.first; p.alpha = 60; c.drawCircle(2070 + (gx / G * 172).coerceIn(-172f, 172f), 293 + (gy / G * 172).coerceIn(-172f, 172f), 38f, p); p.alpha = 255; c.drawCircle(2070 + (gx / G * 172).coerceIn(-172f, 172f), 293 + (gy / G * 172).coerceIn(-172f, 172f), 20f, p); text(c, "G %.2f".format(hypot(gx, gy) / 9.81f), 2070f, 540f, 32f, 0xFFB4B4BC.toInt()) }
                else { text(c, CLOCK.format(LocalTime.now()), 2070f, 320f, 92f) }
            }
        if (side != Side.GAUGES && side != Side.MAP) needle(c, Gauge.SPEED, 2070f, 293f, 205f, go, lit)
        // Maps covers this with its own small window.
        if (Ride.next.isEmpty()) { text(c, "MAPS", frame.centerX(), 800f, 40f, 0xFFB4B4BC.toInt()); text(c, "Tap to open", frame.centerX(), 850f, 28f, 0xFF77777D.toInt(), false) }
        else words(c, Ride.next, frame.left + 30, frame.top + 40, 44f, 300f, 7)
        }
        for (i in Side.entries.indices) { p.color = if (i == side.ordinal) accent.second else 0xFF3A3A40.toInt(); c.drawCircle(1508f + i * 36, 1040f, 8f, p) }
        if (mail && Ride.mail.isNotEmpty() && SystemClock.elapsedRealtime() - Ride.mailAt < 8000) {
            val r = RectF(660f, 24f, 1620f, 150f)
            p.color = 0xF2222228.toInt(); c.drawRoundRect(r, 40f, 40f, p); p.style = Paint.Style.STROKE; p.strokeWidth = 4f; p.color = accent.second; c.drawRoundRect(r, 40f, 40f, p); p.style = Paint.Style.FILL
            words(c, "Message from ${Ride.mail}", r.left + 50, r.top + 34, 48f, r.width() - 100, 1)
        }
    }

    private fun head(c: Canvas) {
        val trip = Ride.trip
        words(c, Ride.next.ifEmpty { if (trip != null) "%.1f km   %s".format(trip.km, time(trip.ended - trip.started)) else if (Ride.last != null) "Trip finished" else "Ready to drive" }, 1329f, 40f, 46f, 520f, 2)
        text(c, CLOCK.format(LocalTime.now()), 1329f, 205f, 40f, 0xFFB4B4BC.toInt(), align = Paint.Align.LEFT)
        if (Ride.cam) { p.color = 0xFFFF3B30.toInt(); c.drawCircle(1500f, 191f, 11f, p); text(c, "Dashcam on", 1522f, 205f, 32f, 0xFFB4B4BC.toInt(), false, Paint.Align.LEFT) }
        if (Ride.link.isNotEmpty()) words(c, Ride.link, 1329f, 235f, 32f, 520f, 1, accent.second, false)
    }

    private fun songCard(c: Canvas) {
        if (!music.there || music.title.isEmpty()) { text(c, "No music", songAt.centerX(), songAt.centerY() + 12, 34f, 0xFF77777D.toInt(), false); return }
        cover(c, RectF(1341f, 797f, 1432f, 888f), 14f)
        words(c, music.title, 1452f, 803f, 36f, 350f, 1)
        words(c, music.artist, 1452f, 848f, 28f, 350f, 1, 0xFF9C9CA4.toInt(), false)
    }

    private fun cover(c: Canvas, r: RectF, round: Float) {
        p.color = 0xFF26262B.toInt(); c.drawRoundRect(r, round, round, p)
        music.art?.let { b -> c.save(); c.clipPath(Path().apply { addRoundRect(r, round, round, Path.Direction.CW) }); c.drawBitmap(b, null, r, p); c.restore() } ?: text(c, "♪", r.centerX(), r.centerY() + r.height() * 0.18f, r.height() * 0.5f, 0xFF77777D.toInt())
    }

    private fun newSong(c: Canvas) {
        val r = RectF(1319f, 322f, 1826f, 1010f)
        p.color = 0xFF141417.toInt(); c.drawRoundRect(r, 30f, 30f, p); p.style = Paint.Style.STROKE; p.strokeWidth = 5f; p.color = accent.second; c.drawRoundRect(r, 30f, 30f, p); p.style = Paint.Style.FILL
        cover(c, RectF(1392f, 352f, 1752f, 712f), 24f)
        words(c, music.artist, 1359f, words(c, music.title, 1359f, 735f, 54f, 430f, 2) + 6, 38f, 430f, 1, 0xFFB4B4BC.toInt(), false)
    }

    private fun lyrics(c: Canvas) {
        cover(c, RectF(130f, 90f, 580f, 540f), 28f)
        val e = words(c, if (music.there) music.title else "Play something in Spotify", 130f, 565f, 50f, 600f, 2)
        words(c, music.artist, 130f, e + 4, 36f, 600f, 1, 0xFF9C9CA4.toInt(), false)
        val n = music.now()
        p.color = 0xFF2A2A2F.toInt(); c.drawRoundRect(RectF(130f, 830f, 750f, 840f), 5f, 5f, p)
        if (music.length > 0) { p.color = accent.first; c.drawRoundRect(RectF(130f, 830f, 130 + 620 * min(1f, n / music.length.toFloat()), 840f), 5f, 5f, p) }
        p.color = 0xFF1E1E23.toInt(); for (i in 0..2) c.drawCircle(230f + i * 210, 945f, 72f, p)
        p.color = Color.WHITE
        fun tri(x: Float, s: Float, d: Int) = c.drawPath(Path().apply { moveTo(x - d * s * .5f, 945 - s * .6f); lineTo(x + d * s * .5f, 945f); lineTo(x - d * s * .5f, 945 + s * .6f); close() }, p)
        tri(235f, 44f, -1); c.drawRect(202f, 919f, 210f, 971f, p); tri(645f, 44f, 1); c.drawRect(670f, 919f, 678f, 971f, p)
        if (music.plays) { c.drawRect(418f, 915f, 432f, 975f, p); c.drawRect(450f, 915f, 464f, 975f, p) } else tri(444f, 54f, 1)
        val l = music.words
        if (l == null) { words(c, if (music.there) music.why else "", 850f, 480f, 50f, 980f, 2, 0xFF9C9CA4.toInt(), false); return }
        val i = l.line(n + 250)
        if (i > 0) words(c, l.lines[i - 1], 850f, 170f, 46f, 980f, 2, 0xFF66666E.toInt(), false)
        val b = words(c, if (i < 0) "♪" else l.lines[i].ifEmpty { "♪" }, 850f, 320f, 88f, 980f, 4)
        l.lines.getOrNull(i + 1)?.let { words(c, it, 850f, maxOf(b + 50, 640f), 46f, 980f, 2, 0xFF8A8A92.toInt(), false) }
    }

    private fun trip(c: Canvas) {
        val t = Ride.trip ?: Ride.last
        text(c, if (Ride.trip != null) "THIS TRIP" else if (t != null) "TRIP FINISHED" else "NO TRIP YET", 60f, 100f, 44f, accent.second, align = Paint.Align.LEFT)
        val sums = if (t == null) emptyList() else listOf("Distance" to "%.1f km".format(t.km), "Fuel" to if (t.litres > 0) "%.2f l".format(t.litres) else "–", "Mileage" to if (t.kpl.isNaN()) "–" else "%.1f km/l".format(t.kpl), "Cost" to if (price > 0) "₹%.0f".format(t.litres * price) else "–",
            "Average" to if (t.average.isNaN()) "–" else "%.0f km/h".format(t.average), "Top speed" to "%.0f km/h".format(t.top), "Time" to time(t.ended - t.started), "Standing" to time(t.idle),
            "Top revs" to "%.0f".format(t.rpm), "Hottest" to if (t.coolant.isNaN()) "–" else "%.0f °C".format(t.coolant), "0 to 100" to Ride.sprint.hundred.let { if (it.isNaN()) "–" else "%.1f s".format(it) }, "Quarter mile" to Ride.sprint.quarter.let { if (it.isNaN()) "–" else "%.1f s".format(it) })
        sums.forEachIndexed { i, (n, v) ->
            val r = RectF(60f + i % 4 * 445, 150f + i / 4 * 265, 485f + i % 4 * 445, 395f + i / 4 * 265)
            box(c, r)
            text(c, n.uppercase(), r.centerX(), r.top + 62, 30f, accent.second); text(c, v, r.centerX(), r.top + 162, 62f)
        }
        if (Ride.trip != null) { box(c, END); text(c, "End this trip", END.centerX(), END.centerY() + 12, 36f) }
    }

    private fun time(ms: Long) = (ms / 60_000).let { if (it < 60) "$it min" else "%d:%02d h".format(it / 60, it % 60) }

    // ---- Fingers ----

    private var downX = 0f
    private var downY = 0f

    override fun onTouchEvent(e: MotionEvent): Boolean {
        // The small one on the options page lets the finger scroll.
        if (!isEnabled) return false
        val k = min(width / w, height / h)
        val px = (e.x - (width - w * k) / 2) / k
        val py = (e.y - (height - h * k) / 2) / k
        val far = px > 1870 - hole
        val x = if (far) px + hole else px / squeeze
        val y = if (far) py else h / 2 + (py - h / 2) / squeeze
        if (e.action == MotionEvent.ACTION_DOWN) { downX = x; downY = y }
        if (e.action != MotionEvent.ACTION_UP) return true
        val d = x - downX
        if (abs(d) > 200 && abs(d) > abs(y - downY) * 2) tap(if (d < 0) "next" else "back")
        else if (frame.contains(x, y)) tap("maps")
        else if (side == Side.GAUGES && songAt.contains(x, y)) tap("music")
        else if (side == Side.GAUGES && x in 1300f..1850f && y < 320) tap("trip")
        else if (side == Side.MUSIC && y > 860 && x in 130f..750f) tap(if (x < 335) "song back" else if (x > 545) "song next" else "play")
        else if (side == Side.TRIP && END.contains(x, y)) tap("end")
        return true
    }

    companion object {
        private const val FROM = 140f
        private const val ROUND = 260f
        private const val LONG = 2.6f
        private val GLOW = listOf(0.34f to 26, 0.22f to 46)
        /** The edge of the circle is half the weight of what sits in the car. */
        private const val G = 9.81f / 2
        private val END = RectF(1520f, 40f, 1840f, 125f)
        private val CLOCK = DateTimeFormatter.ofPattern("H:mm")
    }
}

/** The dashboard for the phone on its stand in the car. */
class DashActivity : Activity(), SensorEventListener {
    private lateinit var view: DashView
    private lateinit var music: Music
    private lateinit var keys: Keys
    private var spark = Ride.spark
    private var last = Ride.last
    private val beat = object : Runnable {
        override fun run() {
            keys.look(Opt.KEYS.on(this@DashActivity) && (Ride.visible || Ride.big))
            if (Ride.spark != spark) { spark = Ride.spark; if (Opt.SPARK.on(this@DashActivity)) view.intro() }
            // What the trip came to shows by itself.
            if (Ride.last !== last) { last = Ride.last; if (last != null) view.side = Side.TRIP }
            view.postDelayed(this, 1000)
        }
    }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        music = Music(this) { if (::view.isInitialized) view.invalidate() }
        view = DashView(this, music)
        keys = Keys(this, music, ::turn)
        setContentView(view)
        view.tap = ::tapped
        window.insetsController?.apply { systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE; hide(WindowInsets.Type.systemBars()) }
        val ask = listOfNotNull(if (!Ride.blue(this)) Manifest.permission.BLUETOOTH_CONNECT else null, if (!Ride.place(this)) Manifest.permission.ACCESS_FINE_LOCATION else null, if (!Ride.place(this)) Manifest.permission.ACCESS_COARSE_LOCATION else null)
        if (ask.isNotEmpty() && saved == null) requestPermissions(ask.toTypedArray(), 1)
        view.settings()
        if (saved == null && Opt.INTRO.on(this)) view.intro()
    }

    override fun onRequestPermissionsResult(code: Int, names: Array<String>, given: IntArray) {
        // Started again, so that Android knows the new kinds of work.
        RideService.stop(this)
        view.postDelayed({ RideService.start(this) }, 500)
    }

    private fun turn(by: Int) {
        val n = Side.entries[(view.side.ordinal + by).mod(Side.entries.size)]
        if (n == Side.MAP) { view.side = n; Ride.maps(this, true) } else { view.side = n; if (Ride.big) { Ride.chosen = false; Ride.back(applicationContext) } }
    }

    private fun tapped(what: String) {
        when (what) {
            "next" -> turn(1)
            "back" -> turn(-1)
            "maps" -> Ride.maps(this, true)
            "music" -> view.side = Side.MUSIC
            "trip" -> view.side = Side.TRIP
            "song next" -> music.step(1)
            "song back" -> music.step(-1)
            "play" -> music.toggle()
            "end" -> Ride.driver?.finish()
        }
    }

    override fun onStart() {
        super.onStart()
        Ride.visible = true; Ride.big = false; Ride.chosen = false
        if (view.side == Side.MAP) view.side = Side.GAUGES
        view.settings()
        music.close(); music.open()
        AlarmListener.again(this)
        RideService.start(this)
        if (Opt.GFORCE.on(this)) getSystemService(SensorManager::class.java).let { m -> m.getDefaultSensor(Sensor.TYPE_LINEAR_ACCELERATION)?.let { m.registerListener(this, it, 60_000) } }
        view.removeCallbacks(beat); view.post(beat)
    }

    override fun onStop() {
        super.onStop()
        Ride.visible = false
        getSystemService(SensorManager::class.java).unregisterListener(this)
    }

    override fun onDestroy() {
        view.removeCallbacks(beat)
        keys.close(); music.close()
        if (isFinishing && Ride.trip == null) RideService.stop(this)
        super.onDestroy()
    }

    /** Sideways is left and right on the screen; braking and speeding up go through the screen. */
    override fun onSensorChanged(e: SensorEvent) {
        val left = display?.rotation == android.view.Surface.ROTATION_90
        view.push(if (left) e.values[1] else -e.values[1], e.values[2])
    }
    override fun onAccuracyChanged(s: Sensor?, a: Int) {}
    override fun onConfigurationChanged(c: Configuration) { super.onConfigurationChanged(c); view.settings() }
}
