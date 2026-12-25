package app.linkagent

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.media.ExifInterface
import android.net.Uri
import android.os.ParcelFileDescriptor
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.OutputStream
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Turns photos of paper into clean pages. Everything happens on the phone. */
object Scanner {
    enum class Look(val label: String) { CLEAN("Clean"), INK("Black and white"), PHOTO("As it is") }

    /** The photo upright and not larger than needed. */
    fun load(f: File, most: Int = 2600): Bitmap? {
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(f.path, o)
        if (o.outWidth <= 0) return null
        val b = BitmapFactory.decodeFile(f.path, BitmapFactory.Options().apply { while (max(o.outWidth, o.outHeight) / (inSampleSize.coerceAtLeast(1) * 2) >= most) inSampleSize = inSampleSize.coerceAtLeast(1) * 2 }) ?: return null
        val turn = when (runCatching { ExifInterface(f.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1)) { 3 -> 180f; 6 -> 90f; 8 -> 270f; else -> 0f }
        val s = min(1f, most / max(b.width, b.height).toFloat())
        if (turn == 0f && s == 1f) return b
        return Bitmap.createBitmap(b, 0, 0, b.width, b.height, Matrix().apply { postScale(s, s); postRotate(turn) }, true)
    }

    private fun light(p: Int) = ((p shr 16 and 255) * 54 + (p shr 8 and 255) * 183 + (p and 255) * 19) shr 8

    /**
     * The corners of the paper, from 0 to 1: top left, top right, bottom right, bottom left. The paper is the largest
     * bright area. If that makes no sense, it is nearly the whole picture.
     */
    fun corners(b: Bitmap): List<Offset> {
        val whole = listOf(Offset(0.04f, 0.04f), Offset(0.96f, 0.04f), Offset(0.96f, 0.96f), Offset(0.04f, 0.96f))
        val w = 160
        val h = (160f * b.height / b.width).roundToInt().coerceIn(40, 400)
        val px = IntArray(w * h)
        Bitmap.createScaledBitmap(b, w, h, true).getPixels(px, 0, w, 0, 0, w, h)
        val raw = IntArray(w * h) { light(px[it]) }
        // Letters and the grain of a table would only be in the way.
        val soft = IntArray(w * h)
        for (y in 0 until h) for (x in 0 until w) {
            var s = 0; var n = 0
            for (j in max(0, y - 2)..min(h - 1, y + 2)) for (i in max(0, x - 2)..min(w - 1, x + 2)) { s += raw[j * w + i]; n++ }
            soft[y * w + x] = s / n
        }
        // The best border between dark and bright (Otsu).
        val count = IntArray(256)
        for (v in soft) count[v]++
        var all = 0L
        for (i in 0..255) all += i.toLong() * count[i]
        var low = 0; var sum = 0L; var best = 0.0; var cut = 128
        for (i in 0..255) {
            low += count[i]
            if (low == 0) continue
            val high = soft.size - low
            if (high == 0) break
            sum += i.toLong() * count[i]
            val d = sum / low.toDouble() - (all - sum) / high.toDouble()
            val v = low.toDouble() * high * d * d
            if (v > best) { best = v; cut = i }
        }
        val seen = BooleanArray(w * h)
        var paper = IntArray(0)
        val stack = IntArray(w * h)
        for (start in soft.indices) if (!seen[start] && soft[start] > cut) {
            var top = 0
            val found = ArrayList<Int>()
            stack[top++] = start; seen[start] = true
            while (top > 0) {
                val i = stack[--top]
                found.add(i)
                val x = i % w
                for (n in intArrayOf(if (x > 0) i - 1 else -1, if (x < w - 1) i + 1 else -1, i - w, i + w)) if (n in soft.indices && !seen[n] && soft[n] > cut) { seen[n] = true; stack[top++] = n }
            }
            if (found.size > paper.size) paper = found.toIntArray()
        }
        if (paper.size < w * h / 12) return whole
        fun far(f: (Int, Int) -> Int) = paper.maxBy { f(it % w, it / w) }.let { Offset((it % w + 0.5f) / w, (it / w + 0.5f) / h) }
        val c = listOf(far { x, y -> -x - y }, far { x, y -> x - y }, far { x, y -> x + y }, far { x, y -> y - x })
        // A real sheet fills most of the shape between its corners.
        var area = 0f
        for (i in 0..3) { val p = c[i]; val q = c[(i + 1) % 4]; area += p.x * q.y - q.x * p.y }
        area = area / 2 * w * h
        return if (area > w * h / 10 && paper.size > area * 0.72f) c else whole
    }

    /** Straightens what is between the corners. */
    fun cut(b: Bitmap, c: List<Offset>, most: Int = 2200): Bitmap {
        val p = c.map { Offset(it.x * b.width, it.y * b.height) }
        fun long(i: Int, j: Int) = hypot(p[i].x - p[j].x, p[i].y - p[j].y)
        var w = max(long(0, 1), long(3, 2)); var h = max(long(0, 3), long(1, 2))
        // Paper that was photographed from the side looks shorter than it is. Near A4 it most likely is A4.
        val r = max(w, h) / min(w, h).coerceAtLeast(1f)
        if (r in 1.25f..1.6f) if (h > w) h = w * 1.4142f else w = h * 1.4142f
        val s = min(1f, most / max(w, h))
        val out = Bitmap.createBitmap((w * s).roundToInt().coerceAtLeast(8), (h * s).roundToInt().coerceAtLeast(8), Bitmap.Config.ARGB_8888)
        val m = Matrix()
        val x = out.width.toFloat(); val y = out.height.toFloat()
        m.setPolyToPoly(floatArrayOf(p[0].x, p[0].y, p[1].x, p[1].y, p[2].x, p[2].y, p[3].x, p[3].y), 0, floatArrayOf(0f, 0f, x, 0f, x, y, 0f, y), 0, 4)
        Canvas(out).drawBitmap(b, m, Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG))
        return out
    }

    /** Takes the shadows away: every place is compared with how bright the paper is around it. */
    fun clean(b: Bitmap, how: Look): Bitmap {
        if (how == Look.PHOTO) return b
        val w = b.width; val h = b.height
        val cell = max(16, max(w, h) / 60)
        val gw = (w + cell - 1) / cell; val gh = (h + cell - 1) / cell
        val px = IntArray(w * h)
        b.getPixels(px, 0, w, 0, 0, w, h)
        // How bright the paper is in each part: what most of its brightest points have.
        var paper = FloatArray(gw * gh)
        val count = IntArray(256)
        for (gy in 0 until gh) for (gx in 0 until gw) {
            count.fill(0)
            var n = 0
            for (y in gy * cell until min(h, (gy + 1) * cell) step 2) for (x in gx * cell until min(w, (gx + 1) * cell) step 2) { count[light(px[y * w + x])]++; n++ }
            var left = n / 5
            var v = 255
            while (v > 0 && left - count[v] > 0) { left -= count[v]; v-- }
            paper[gy * gw + gx] = v.toFloat()
        }
        // A picture or a black bar is no shadow: such parts take over what is around them.
        repeat(3) {
            val o = paper
            paper = FloatArray(gw * gh) { i ->
                val x = i % gw; val y = i / gw
                var s = 0f; var n = 0; var top = 0f
                for (j in max(0, y - 1)..min(gh - 1, y + 1)) for (k in max(0, x - 1)..min(gw - 1, x + 1)) { s += o[j * gw + k]; n++; top = max(top, o[j * gw + k]) }
                if (o[i] < top * 0.72f) top * 0.94f else s / n
            }
        }
        for (y in 0 until h) {
            val fy = ((y + 0.5f) / cell - 0.5f).coerceIn(0f, gh - 1f); val y0 = fy.toInt(); val y1 = min(gh - 1, y0 + 1); val ty = fy - y0
            for (x in 0 until w) {
                val fx = ((x + 0.5f) / cell - 0.5f).coerceIn(0f, gw - 1f); val x0 = fx.toInt(); val x1 = min(gw - 1, x0 + 1); val tx = fx - x0
                val white = max(40f, (paper[y0 * gw + x0] * (1 - tx) + paper[y0 * gw + x1] * tx) * (1 - ty) + (paper[y1 * gw + x0] * (1 - tx) + paper[y1 * gw + x1] * tx) * ty)
                val p = px[y * w + x]
                fun fix(v: Int): Int { val t = ((v / white - 0.12f) / 0.8f).coerceIn(0f, 1f); return (255 * t * (2 - t).let { k -> 0.6f * k + 0.4f }).toInt().coerceIn(0, 255) }
                px[y * w + x] = if (how == Look.INK) (light(p) / white).let { l -> val t = ((l - 0.55f) / 0.25f).coerceIn(0f, 1f); val g = (255 * t).toInt(); -0x1000000 or (g * 0x10101) }
                    else -0x1000000 or (fix(p shr 16 and 255) shl 16) or (fix(p shr 8 and 255) shl 8) or fix(p and 255)
            }
        }
        return Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888)
    }

    /** A PDF that holds the pages as JPEG, which keeps it small. */
    fun pdf(pages: List<Bitmap>, out: OutputStream) {
        val b = ByteArrayOutputStream()
        val at = ArrayList<Int>()
        fun put(s: String) = b.write(s.toByteArray(Charsets.ISO_8859_1))
        fun obj(s: String, data: ByteArray? = null) {
            at += b.size()
            put("${at.size} 0 obj\n$s\n")
            if (data != null) { put("stream\n"); b.write(data); put("\nendstream\n") }
            put("endobj\n")
        }
        put("%PDF-1.4\n%\u00e2\u00e3\u00cf\u00d3\n")
        obj("<< /Type /Catalog /Pages 2 0 R >>")
        obj("<< /Type /Pages /Count ${pages.size} /Kids [${pages.indices.joinToString(" ") { "${3 + it * 3} 0 R" }}] >>")
        pages.forEachIndexed { i, p ->
            // As large as A4, whichever way round.
            val s = 841.89f / max(p.width, p.height)
            val w = "%.2f".format(java.util.Locale.ROOT, p.width * s); val h = "%.2f".format(java.util.Locale.ROOT, p.height * s)
            val jpg = ByteArrayOutputStream().also { p.compress(Bitmap.CompressFormat.JPEG, 82, it) }.toByteArray()
            val show = "q $w 0 0 $h 0 0 cm /I Do Q".toByteArray()
            obj("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 $w $h] /Resources << /XObject << /I ${5 + i * 3} 0 R >> >> /Contents ${4 + i * 3} 0 R >>")
            obj("<< /Length ${show.size} >>", show)
            obj("<< /Type /XObject /Subtype /Image /Width ${p.width} /Height ${p.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${jpg.size} >>", jpg)
        }
        val x = b.size()
        put("xref\n0 ${at.size + 1}\n0000000000 65535 f \n")
        for (a in at) put("%010d 00000 n \n".format(java.util.Locale.ROOT, a))
        put("trailer\n<< /Size ${at.size + 1} /Root 1 0 R >>\nstartxref\n$x\n%%EOF\n")
        b.writeTo(out)
    }

    fun photo(c: Context) = File(c.cacheDir, "scan.jpg")
    fun uri(c: Context): Uri = Uri.parse("content://${c.packageName}.scan/scan.jpg")
}

/** Lets the camera app write the one photo into this app's cache. */
class ScanProvider : ContentProvider() {
    override fun onCreate() = true
    override fun openFile(u: Uri, mode: String): ParcelFileDescriptor? =
        ParcelFileDescriptor.open(Scanner.photo(context!!), ParcelFileDescriptor.parseMode(mode))
    override fun query(u: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
    override fun getType(u: Uri) = "image/jpeg"
    override fun insert(u: Uri, v: ContentValues?) = null
    override fun delete(u: Uri, s: String?, a: Array<String>?) = 0
    override fun update(u: Uri, v: ContentValues?, s: String?, a: Array<String>?) = 0
}

/** The photo that is being cut out, and the pages that are done. */
class Paper {
    var photo by mutableStateOf<Bitmap?>(null)
    val at = mutableStateListOf<Offset>()
    val pages = mutableStateListOf<Bitmap>()
    var look by mutableStateOf(Scanner.Look.CLEAN)

    fun take(b: Bitmap) { at.clear(); at.addAll(Scanner.corners(b)); photo = b }
}

@Composable
fun PaperPage(p: Paper, v: View, a: Acts) = Column(Modifier.fillMaxSize().background(Ink.back).statusBarsPadding().navigationBarsPadding(), Arrangement.spacedBy(12.dp)) {
    val photo = p.photo
    androidx.activity.compose.BackHandler { if (photo != null) p.photo = null else v.page = Page.MAIN }
    Row(Modifier.fillMaxWidth().padding(8.dp, 14.dp, 20.dp, 0.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        Round(Draw.BACK, "Back", back = Color.Transparent) { if (photo != null) p.photo = null else v.page = Page.MAIN }
        Column {
            T(if (photo != null) "Edges" else "Scan", size = 24f, weight = 650)
            T(if (photo != null) "Drag the dots to the corners of the paper." else if (p.pages.isEmpty()) "Paper becomes a clean PDF on the laptop." else if (p.pages.size == 1) "1 page" else "${p.pages.size} pages", size = 13f, color = Ink.dim)
        }
    }
    Box(Modifier.weight(1f).fillMaxWidth().padding(20.dp, 4.dp), Alignment.Center) {
        if (photo != null) Box(Modifier.aspectRatio(photo.width / photo.height.toFloat())) {
            Image(remember(photo) { photo.asImageBitmap() }, null, Modifier.fillMaxSize().clip(RoundedCornerShape(12.dp)), contentScale = ContentScale.FillBounds)
            Canvas(Modifier.fillMaxSize().semantics { contentDescription = "The corners of the paper" }.pointerInput(photo) {
                awaitEachGesture {
                    val d = awaitFirstDown()
                    val i = p.at.indices.minBy { k -> hypot(p.at[k].x * size.width - d.position.x, p.at[k].y * size.height - d.position.y) }
                    // The dot keeps its distance to the finger, which would hide it otherwise.
                    val off = Offset(p.at[i].x * size.width, p.at[i].y * size.height) - d.position
                    drag(d.id) { c -> c.consume(); val q = c.position + off; p.at[i] = Offset((q.x / size.width).coerceIn(0f, 1f), (q.y / size.height).coerceIn(0f, 1f)) }
                }
            }) {
                val c = p.at.map { Offset(it.x * size.width, it.y * size.height) }
                if (c.size < 4) return@Canvas
                val shape = Path().apply { moveTo(c[0].x, c[0].y); for (k in 1..3) lineTo(c[k].x, c[k].y); close() }
                drawPath(shape, Ink.accent.copy(alpha = 0.18f))
                drawPath(shape, Ink.accent, style = Stroke(2.5.dp.toPx()))
                for (q in c) { drawCircle(Ink.back, 13.dp.toPx(), q); drawCircle(Ink.accent, 9.dp.toPx(), q) }
            }
        } else if (p.pages.isEmpty()) Column(Modifier.padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
            Icon(Draw.FILE, color = Ink.accent, size = 44.dp)
            T("Put the paper on something darker, and take a photo from above.", color = Ink.soft, align = androidx.compose.ui.text.style.TextAlign.Center)
        } else LazyRow(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            itemsIndexed(p.pages) { i, b ->
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Image(remember(b) { b.asImageBitmap() }, "Page ${i + 1}", Modifier.weight(1f, false).aspectRatio(b.width / b.height.toFloat(), true).clip(RoundedCornerShape(10.dp)))
                    Btn("Remove", kind = Kind.PLAIN, height = 40.dp) { p.pages.removeAt(i) }
                }
            }
        }
    }
    Column(Modifier.padding(20.dp, 0.dp, 20.dp, 14.dp), Arrangement.spacedBy(10.dp)) {
        if (photo != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { for (l in Scanner.Look.entries) Btn(l.label, Modifier.weight(if (l == Scanner.Look.INK) 1.5f else 1f), if (p.look == l) Kind.STRONG else Kind.SOLID, height = 44.dp) { p.look = l } }
            Btn("Use this page", Modifier.fillMaxWidth(), Kind.STRONG, Draw.CHECK, 54.dp) { a.paper(p, true) }
        } else {
            Btn(if (p.pages.isEmpty()) "Take a photo" else "Add a page", Modifier.fillMaxWidth(), if (p.pages.isEmpty()) Kind.STRONG else Kind.SOLID, Draw.CAMERA, 54.dp) { a.camera(p) }
            if (p.pages.isNotEmpty()) Btn("Send to the laptop", Modifier.fillMaxWidth(), Kind.STRONG, Draw.SEND, 54.dp) { a.paper(p, false) }
        }
    }
}
