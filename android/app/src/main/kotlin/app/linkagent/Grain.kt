package app.linkagent

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb

/**
 * Hundreds of dots in one go. Each is a small square with a picture of a dot on it, all of them are one single order to the
 * graphics chip, and nothing is left behind in memory that has to be cleaned up. Only for the thread that draws.
 */
object Grain {
    private const val MOST = 2048
    /** About as large as the dots are on a screen, or their edges get rough. */
    private const val PIC = 16
    private val at = FloatArray(MOST * 8)
    private val on = FloatArray(MOST * 8)
    private val ink = IntArray(MOST * 8)
    private val order = ShortArray(MOST * 6)
    private var n = 0
    private val paint by lazy {
        val b = Bitmap.createBitmap(PIC, PIC, Bitmap.Config.ARGB_8888)
        Canvas(b).drawCircle(PIC / 2f, PIC / 2f, PIC / 2f - 1f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = -1 })
        Paint(Paint.FILTER_BITMAP_FLAG).apply { shader = BitmapShader(b, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP) }
    }

    init {
        val p = PIC.toFloat()
        for (i in 0 until MOST) {
            on[i * 8 + 2] = p; on[i * 8 + 4] = p; on[i * 8 + 5] = p; on[i * 8 + 7] = p
            intArrayOf(0, 1, 2, 0, 2, 3).forEachIndexed { k, v -> order[i * 6 + k] = (i * 4 + v).toShort() }
        }
    }

    fun begin() { n = 0 }

    /** A dot around this place, [wide] from side to side. */
    fun add(x: Float, y: Float, wide: Float, color: Int) {
        if (n == MOST) return
        val r = wide * 0.5f * PIC / (PIC - 2)
        val i = n * 8
        at[i] = x - r; at[i + 1] = y - r; at[i + 2] = x + r; at[i + 3] = y - r
        at[i + 4] = x + r; at[i + 5] = y + r; at[i + 6] = x - r; at[i + 7] = y + r
        val c = n * 4
        ink[c] = color; ink[c + 1] = color; ink[c + 2] = color; ink[c + 3] = color
        n++
    }

    fun end(s: DrawScope) {
        if (n > 0) s.drawIntoCanvas { it.nativeCanvas.drawVertices(Canvas.VertexMode.TRIANGLES, n * 8, at, 0, on, 0, ink, 0, order, 0, n * 6, paint) }
        n = 0
    }

    // ---- Mixing colours is slow, and the same ones are needed in every picture.

    const val STEPS = 16
    private val scales = HashMap<Long, IntArray>()

    /** From a dot that is off to one that is fully on. */
    fun scale(unlit: Color, ink: (Float) -> Color): IntArray {
        val key = (unlit.toArgb() * 31L + ink(1f).toArgb()) * 31L + ink(0.5f).toArgb()
        if (scales.size > 300) scales.clear()
        return scales.getOrPut(key) { IntArray(STEPS + 1) { val v = it / STEPS.toFloat(); (if (it == 0) unlit else lerp(unlit, ink(v), 0.25f + 0.75f * v)).toArgb() } }
    }

    private val sets = HashMap<List<Any>, IntArray>()

    /** Any other colours that belong together, by what they are made of. */
    fun set(vararg from: Any, make: () -> List<Color>): IntArray {
        if (sets.size > 300) sets.clear()
        return sets.getOrPut(from.asList()) { make().let { l -> IntArray(l.size) { l[it].toArgb() } } }
    }
}
