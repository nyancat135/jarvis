package com.jarvis.assistant

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.util.AttributeSet
import android.view.View
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/** Canvas-drawn arc reactor that changes with the assistant state. */
class OrbView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {

    enum class State { IDLE, LISTENING, THINKING, SPEAKING }

    var state: State = State.IDLE
        set(value) {
            field = value
            invalidate()
        }

    /** Microphone level from 0 to 1, used while listening. */
    var level: Float = 0f

    private val density = resources.displayMetrics.density
    private fun dp(v: Float): Float = v * density

    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rect = RectF()
    private var lastFrameNs = 0L
    private var rotation = 0f
    private var phase = 0f

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val now = System.nanoTime()
        val dt = if (lastFrameNs == 0L) 0f else ((now - lastFrameNs) / 1_000_000_000f).coerceAtMost(0.1f)
        lastFrameNs = now

        val speed = when (state) {
            State.IDLE -> 9f
            State.LISTENING -> 46f
            State.THINKING -> 88f
            State.SPEAKING -> 30f
        }
        val pulseSpeed = when (state) {
            State.IDLE -> 1.5f
            State.LISTENING -> 4.2f
            State.THINKING -> 7f
            State.SPEAKING -> 9f
        }
        rotation = (rotation + dt * speed) % 360f
        phase += dt * pulseSpeed

        val cx = width / 2f
        val cy = height / 2f
        val r = min(width, height) / 2f - dp(6f)
        if (r <= 0f) return

        val accent = if (state == State.LISTENING) Palette.AMBER else Palette.CYAN
        val energy = when (state) {
            State.IDLE -> 0.18f + 0.05f * sin(phase)
            State.LISTENING -> 0.55f + 0.45f * (level.coerceIn(0f, 1f) * 0.6f + 0.4f * (0.5f + 0.5f * sin(phase * 1.3f)))
            State.THINKING -> 0.45f + 0.2f * sin(phase * 1.7f)
            State.SPEAKING -> 0.5f + 0.5f * (0.5f + 0.5f * sin(phase))
        }.coerceIn(0f, 1f)

        // Soft glow behind the reactor.
        paint.style = Paint.Style.FILL
        paint.shader = RadialGradient(
            cx, cy, r * 0.95f,
            intArrayOf(withAlpha(accent, (28 + 34 * energy).toInt()), withAlpha(accent, 0)),
            floatArrayOf(0.2f, 1f),
            Shader.TileMode.CLAMP
        )
        canvas.drawCircle(cx, cy, r * 0.95f, paint)
        paint.shader = null

        // Outer tick ring.
        for (i in 0 until 72) {
            val angle = Math.toRadians((i * 5f + rotation * 0.35f).toDouble())
            val major = i % 6 == 0
            val radius = r * (if (major) 0.92f else 0.95f)
            val x = cx + (cos(angle) * radius).toFloat()
            val y = cy + (sin(angle) * radius).toFloat()
            paint.style = Paint.Style.FILL
            paint.color = withAlpha(accent, if (major) 150 else 55)
            canvas.drawCircle(x, y, dp(if (major) 1.6f else 0.9f), paint)
        }

        // Rotating accent arcs.
        paint.style = Paint.Style.STROKE
        paint.strokeCap = Paint.Cap.ROUND
        rect.set(cx - r * 0.82f, cy - r * 0.82f, cx + r * 0.82f, cy + r * 0.82f)
        paint.strokeWidth = dp(2.2f)
        paint.color = withAlpha(accent, 210)
        canvas.drawArc(rect, rotation * 1.3f, 64f, false, paint)
        paint.color = withAlpha(Palette.CYAN_DEEP, 170)
        canvas.drawArc(rect, rotation * 1.3f + 180f, 42f, false, paint)
        paint.color = withAlpha(Palette.AMBER, 180)
        canvas.drawArc(rect, -rotation * 0.8f, 30f, false, paint)

        // Dotted inner ring (counter-rotating).
        val dotRadius = r * 0.62f
        paint.style = Paint.Style.FILL
        for (i in 0 until 40) {
            val angle = Math.toRadians((i * 9f - rotation * 0.9f).toDouble())
            val x = cx + (cos(angle) * dotRadius).toFloat()
            val y = cy + (sin(angle) * dotRadius).toFloat()
            paint.color = withAlpha(accent, if (i % 2 == 0) 150 else 70)
            canvas.drawCircle(x, y, dp(1.1f), paint)
        }

        // Reactor core.
        val coreR = r * 0.42f
        paint.style = Paint.Style.FILL
        paint.shader = RadialGradient(
            cx, cy, coreR,
            intArrayOf(0xFF18485A.toInt(), 0xFF08161F.toInt(), 0xFF030A10.toInt()),
            floatArrayOf(0f, 0.62f, 1f),
            Shader.TileMode.CLAMP
        )
        canvas.drawCircle(cx, cy, coreR, paint)
        paint.shader = null
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = dp(1.6f)
        paint.color = withAlpha(accent, 220)
        canvas.drawCircle(cx, cy, coreR, paint)

        // Inner highlight arcs: the "eye".
        rect.set(cx - coreR * 0.72f, cy - coreR * 0.72f, cx + coreR * 0.72f, cy + coreR * 0.72f)
        paint.strokeWidth = dp(2f)
        paint.color = withAlpha(Palette.CYAN_SOFT, 230)
        canvas.drawArc(rect, 200f + rotation * 0.6f, 96f, false, paint)
        paint.color = withAlpha(Palette.AMBER, 210)
        canvas.drawArc(rect, 20f - rotation * 0.5f, 74f, false, paint)

        // Bright core dot that breathes with the voice.
        val dotR = dp(5f + 5f * energy)
        paint.style = Paint.Style.FILL
        paint.shader = RadialGradient(
            cx, cy, dotR * 2.2f,
            intArrayOf(withAlpha(Color.WHITE, 235), withAlpha(accent, 180), withAlpha(accent, 0)),
            floatArrayOf(0f, 0.45f, 1f),
            Shader.TileMode.CLAMP
        )
        canvas.drawCircle(cx, cy, dotR * 2.2f, paint)
        paint.shader = null

        postInvalidateOnAnimation()
    }

    private fun withAlpha(color: Int, alpha: Int): Int =
        Color.argb(alpha.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color))

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        lastFrameNs = 0L
    }
}
