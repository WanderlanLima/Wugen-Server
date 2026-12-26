package dev.ksnexus.rugenhost

import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.Shader
import android.graphics.drawable.Drawable

/*
 * The look of Wugen's Strike theme (`strikegen.rs` in the game): a graphite
 * ground under one leaning beam, and slabs that lean with it. The slabs are
 * drawn, not scaled pictures, so they lean the same at any width. Named by
 * class in `res/drawable`.
 */

private val density = Resources.getSystem().displayMetrics.density

private fun dp(n: Float) = n * density

/** How far a slab of this height leans to the right. */
private fun lean(height: Float) = minOf(height * 0.24f, dp(16f))

/** What a slab is painted with. [edge]: a line around it, and how wide in dp. */
class Paintwork(val from: Int, val to: Int, val edge: Int = 0, val width: Float = 0f)

object Strike {
    const val CARMINE = 0xFFED1740.toInt()
    const val DEEP = 0xFFAD082B.toInt()
    const val BLUE = 0xFF2654FF.toInt()
    const val COAL = 0xFF0D0D0F.toInt()
    const val SLATE = 0xFF303036.toInt()
    const val PAPER = Color.WHITE
    const val GOOD = 0xFF5CE2A0.toInt()
    const val WAIT = 0xFFFFDB40.toInt()
    const val IDLE = 0xFF96919F.toInt()

    val primary = Paintwork(CARMINE, DEEP)
    val slate = Paintwork(SLATE, 0xFF1D1D21.toInt(), 0xFF4A4A52.toInt(), 1f)
    val danger = Paintwork(0xFF241014.toInt(), 0xFF1A0D10.toInt(), CARMINE, 1.5f)
}

/** A leaning slab, one look in each state. */
open class Slab(private val rest: Paintwork, private val checked: Paintwork = rest) : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val path = Path()
    private var strength = 255

    private fun has(state: Int) = getState().contains(state)

    override fun isStateful() = true

    override fun onStateChange(state: IntArray): Boolean {
        invalidateSelf()
        return true
    }

    override fun draw(canvas: Canvas) {
        val look = if (has(android.R.attr.state_checked)) checked else rest
        val off = !has(android.R.attr.state_enabled)
        val focused = has(android.R.attr.state_focused)
        val edge = if (focused) dp(2f) else dp(look.width)
        val b = bounds
        val half = edge / 2
        val (l, t, r) = Triple(b.left + half, b.top + half, b.right - half)
        val bottom = b.bottom - half
        val lean = lean(bottom - t)
        path.rewind()
        path.moveTo(l + lean, t)
        path.lineTo(r, t)
        path.lineTo(r - lean, bottom)
        path.lineTo(l, bottom)
        path.close()
        paint.style = Paint.Style.FILL
        paint.shader = LinearGradient(l, t, r, bottom, look.from, look.to, Shader.TileMode.CLAMP)
        paint.alpha = if (off) strength * 2 / 5 else strength
        canvas.drawPath(path, paint)
        paint.shader = null
        if (has(android.R.attr.state_pressed)) {
            paint.color = 0x38FFFFFF
            canvas.drawPath(path, paint)
        }
        if (edge > 0f) {
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = edge
            paint.color = if (focused) Strike.PAPER else look.edge
            if (off) paint.alpha = 100
            canvas.drawPath(path, paint)
        }
    }

    override fun setAlpha(alpha: Int) {
        strength = alpha
        invalidateSelf()
    }

    override fun getAlpha() = strength
    override fun setColorFilter(filter: ColorFilter?) {
        paint.colorFilter = filter
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSLUCENT
}

class PrimarySlab : Slab(Strike.primary)
class SlateSlab : Slab(Strike.slate)
class DangerSlab : Slab(Strike.danger)
class ChoiceSlab : Slab(Strike.slate, Strike.primary)

/** The mark of a choice that is on or off: a small slab, full when on. */
class MarkSlab : Slab(
    Paintwork(0xFF17171A.toInt(), 0xFF17171A.toInt(), 0xFF8A8694.toInt(), 1.5f),
    Paintwork(Strike.CARMINE, Strike.CARMINE, Strike.PAPER, 1.5f),
) {
    override fun getIntrinsicWidth() = dp(30f).toInt()
    override fun getIntrinsicHeight() = dp(22f).toInt()
}

/** One of the server's colours; the chosen one has a white edge. */
class ColorSlab(rgb: Int, chosen: Boolean) :
    Slab(Paintwork(Color.BLACK or rgb, Color.BLACK or rgb, Strike.PAPER, if (chosen) 3.5f else 0f))

/** The ground of every screen. A scrolling view keeps it in place. */
class Beam : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val path = Path()

    override fun onBoundsChange(bounds: Rect) = invalidateSelf()

    override fun draw(canvas: Canvas) {
        val b = bounds
        canvas.drawColor(Strike.COAL)
        if (b.isEmpty) return
        val top = b.top.toFloat()
        // long enough on a phone on its side too, where it would be all beam
        val tall = minOf(b.height().toFloat(), dp(560f))
        val slope = tall * 0.46f
        val x = b.right - dp(34f)
        fun strip(from: Float, wide: Float, color: Int, strength: Int) {
            path.rewind()
            path.moveTo(x + from, top)
            path.lineTo(x + from + wide, top)
            path.lineTo(x + from + wide - slope, top + tall)
            path.lineTo(x + from - slope, top + tall)
            path.close()
            val rgb = color and 0xFFFFFF
            paint.shader = LinearGradient(
                0f, top, 0f, top + tall,
                intArrayOf(rgb or (strength shl 24), rgb or (strength * 2 / 5 shl 24), rgb),
                floatArrayOf(0f, 0.4f, 1f), Shader.TileMode.CLAMP,
            )
            canvas.drawPath(path, paint)
        }
        strip(-dp(64f), dp(64f), Strike.CARMINE, 235)
        strip(dp(5f), dp(2f), Strike.PAPER, 220)
        strip(dp(11f), dp(3f), Strike.BLUE, 235)
        paint.shader = null
    }

    override fun setAlpha(alpha: Int) {}
    override fun setColorFilter(filter: ColorFilter?) {}

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.OPAQUE
}
