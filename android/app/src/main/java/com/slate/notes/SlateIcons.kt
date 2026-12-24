package com.slate.notes

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF

/**
 * Exact 1:1 Android Canvas port of Windows Slate `app/src/icons.rs` (16x16 vector coordinate grid).
 */
object SlateIcons {
    enum class Kind {
        SIDEBAR, NOTES, FOLDER, FOLDER_PLUS, TASKS, LOCK, UNLOCK, TRASH, RESTORE,
        PLUS, SEARCH, PIN, PIN_FILLED, CLOSE, CHECK, CHEVRON_LEFT, CHEVRON_DOWN,
        BOLD, ITALIC, BULLET, NUMBERED, TABLE, HEADING, CODE, QUOTE, DIVIDER,
        IMAGE, SKETCH, MIC, SHARE, SUN, MOON, ERASER, UNDO, PLAY, STOP,
        INFO, WARN, COPY, SAVE_AS, PDF, ALIGN_LEFT, ALIGN_CENTER, LINK, TAG,
        EDIT, MOVE_FOLDER, SOURCE
    }

    fun draw(canvas: Canvas, kind: Kind, cx: Float, cy: Float, size: Float, color: Int, strokeW: Float = 1.6f) {
        val s = size / 16f
        val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.color = color
            style = Paint.Style.STROKE
            this.strokeWidth = strokeW
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
        val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.color = color
            style = Paint.Style.FILL
        }
        fun x(v: Float) = cx + (v - 8f) * s
        fun y(v: Float) = cy + (v - 8f) * s
        fun line(x1: Float, y1: Float, x2: Float, y2: Float) = canvas.drawLine(x(x1), y(y1), x(x2), y(y2), p)
        fun rr(l: Float, t: Float, w: Float, h: Float, r: Float, doFill: Boolean = false) =
            canvas.drawRoundRect(RectF(x(l), y(t), x(l + w), y(t + h)), r * s, r * s, if (doFill) fill else p)
        fun dot(px: Float, py: Float, r: Float) = canvas.drawCircle(x(px), y(py), r * s, fill)

        when (kind) {
            Kind.SIDEBAR -> { rr(2f, 2.5f, 12f, 11f, 2.2f); line(6f, 2.8f, 6f, 13.2f); line(3.8f, 5.8f, 4.4f, 5.8f); line(3.8f, 8.2f, 4.4f, 8.2f) }
            Kind.NOTES -> { rr(3f, 2f, 10f, 12f, 2f); line(5.5f, 5.5f, 10.5f, 5.5f); line(5.5f, 8f, 10.5f, 8f); line(5.5f, 10.5f, 8.5f, 10.5f) }
            Kind.FOLDER, Kind.MOVE_FOLDER -> {
                line(2f, 4f, 6.2f, 4f); line(6.2f, 4f, 7.6f, 5.6f); line(7.6f, 5.6f, 14f, 5.6f)
                line(14f, 5.6f, 14f, 12.5f); line(14f, 12.5f, 2f, 12.5f); line(2f, 12.5f, 2f, 4f)
            }
            Kind.FOLDER_PLUS -> {
                line(2f, 4f, 6.2f, 4f); line(6.2f, 4f, 7.6f, 5.6f); line(7.6f, 5.6f, 14f, 5.6f)
                line(14f, 5.6f, 14f, 12.5f); line(14f, 12.5f, 2f, 12.5f); line(2f, 12.5f, 2f, 4f)
                line(8f, 7.4f, 8f, 10.8f); line(6.3f, 9.1f, 9.7f, 9.1f)
            }
            Kind.TASKS -> { rr(2.5f, 2.5f, 11f, 11f, 2.6f); line(5.2f, 8.2f, 7.2f, 10.2f); line(7.2f, 10.2f, 11f, 5.8f) }
            Kind.LOCK -> {
                rr(3f, 7f, 10f, 7f, 1.8f); line(5.2f, 7f, 5.2f, 4.8f); line(10.8f, 7f, 10.8f, 4.8f)
                line(5.2f, 4.8f, 6.4f, 3f); line(6.4f, 3f, 9.6f, 3f); line(9.6f, 3f, 10.8f, 4.8f); dot(8f, 10.5f, 0.9f)
            }
            Kind.UNLOCK -> {
                rr(3f, 7f, 10f, 7f, 1.8f); line(5.2f, 7f, 5.2f, 4.5f); line(5.2f, 4.5f, 6.4f, 2.8f)
                line(6.4f, 2.8f, 9.6f, 2.8f); line(9.6f, 2.8f, 10.8f, 4.2f); dot(8f, 10.5f, 0.9f)
            }
            Kind.TRASH -> {
                line(2.8f, 4.5f, 13.2f, 4.5f); line(6f, 4.5f, 6.5f, 2.6f); line(6.5f, 2.6f, 9.5f, 2.6f)
                line(9.5f, 2.6f, 10f, 4.5f); line(4.2f, 4.5f, 4.8f, 13.2f); line(4.8f, 13.2f, 11.2f, 13.2f)
                line(11.2f, 13.2f, 11.8f, 4.5f); line(6.8f, 7.2f, 6.8f, 10.8f); line(9.2f, 7.2f, 9.2f, 10.8f)
            }
            Kind.RESTORE -> { canvas.drawCircle(x(8f), y(8.2f), 4.6f * s, p); line(4.5f, 4f, 3.2f, 6.8f); line(3.2f, 6.8f, 6f, 6.2f) }
            Kind.PLUS -> { line(8f, 3.2f, 8f, 12.8f); line(3.2f, 8f, 12.8f, 8f) }
            Kind.SEARCH -> { canvas.drawCircle(x(7f), y(7f), 4.2f * s, p); line(10.1f, 10.1f, 13.4f, 13.4f) }
            Kind.PIN -> { line(5.2f, 3.2f, 10.8f, 3.2f); line(6.4f, 3.2f, 5.4f, 8.2f); line(9.6f, 3.2f, 10.6f, 8.2f); line(4f, 8.2f, 12f, 8.2f); line(8f, 8.2f, 8f, 13.5f) }
            Kind.PIN_FILLED -> { rr(4.8f, 2.8f, 6.4f, 5.2f, 1.4f, true); line(3.8f, 8.2f, 12.2f, 8.2f); line(8f, 8.2f, 8f, 13.5f) }
            Kind.CLOSE -> { line(4.2f, 4.2f, 11.8f, 11.8f); line(11.8f, 4.2f, 4.2f, 11.8f) }
            Kind.CHECK -> { line(3.2f, 8.2f, 6.5f, 11.6f); line(6.5f, 11.6f, 12.8f, 4.6f) }
            Kind.CHEVRON_LEFT -> { line(10f, 3.5f, 5.5f, 8f); line(5.5f, 8f, 10f, 12.5f) }
            Kind.CHEVRON_DOWN -> { line(3.8f, 6f, 8f, 10.2f); line(8f, 10.2f, 12.2f, 6f) }
            Kind.BOLD -> {
                line(4.5f, 3.2f, 4.5f, 12.8f); line(4.5f, 3.2f, 9.2f, 3.2f); line(9.2f, 3.2f, 10.8f, 5.2f)
                line(10.8f, 5.2f, 9.2f, 7.6f); line(4.5f, 7.6f, 10f, 7.6f); line(10f, 7.6f, 11.5f, 10.2f)
                line(11.5f, 10.2f, 9.8f, 12.8f); line(9.8f, 12.8f, 4.5f, 12.8f)
            }
            Kind.ITALIC -> { line(6.6f, 3.4f, 11.4f, 3.4f); line(4.6f, 12.6f, 9.4f, 12.6f); line(9.2f, 3.4f, 6.8f, 12.6f) }
            Kind.BULLET -> { dot(3.8f, 5f, 1f); dot(3.8f, 8f, 1f); dot(3.8f, 11f, 1f); line(6.8f, 5f, 13f, 5f); line(6.8f, 8f, 13f, 8f); line(6.8f, 11f, 13f, 11f) }
            Kind.NUMBERED -> { line(3.5f, 4.5f, 4.5f, 3.5f); line(4.5f, 3.5f, 4.5f, 6.5f); line(7.2f, 5f, 13.2f, 5f); line(7.2f, 8.5f, 13.2f, 8.5f); line(7.2f, 12f, 13.2f, 12f) }
            Kind.TABLE -> { rr(2.2f, 3f, 11.6f, 10f, 1.5f); line(2.2f, 6.5f, 13.8f, 6.5f); line(2.2f, 9.8f, 13.8f, 9.8f); line(6.2f, 3f, 6.2f, 13f); line(10f, 3f, 10f, 13f) }
            Kind.HEADING -> { line(4f, 3.2f, 4f, 12.8f); line(12f, 3.2f, 12f, 12.8f); line(4f, 8f, 12f, 8f) }
            Kind.CODE, Kind.SOURCE -> { line(5.5f, 4.8f, 2.5f, 8f); line(2.5f, 8f, 5.5f, 11.2f); line(10.5f, 4.8f, 13.5f, 8f); line(13.5f, 8f, 10.5f, 11.2f) }
            Kind.QUOTE -> { line(4f, 3.5f, 4f, 12.5f); line(7.2f, 5.5f, 13f, 5.5f); line(7.2f, 8.5f, 12.2f, 8.5f); line(7.2f, 11.5f, 10f, 11.5f) }
            Kind.DIVIDER -> line(2.5f, 8f, 13.5f, 8f)
            Kind.IMAGE -> { rr(2.2f, 2.8f, 11.6f, 10.4f, 2f); dot(5.8f, 6.2f, 1.1f); line(2.8f, 11.4f, 6.2f, 8.2f); line(6.2f, 8.2f, 9f, 10.6f); line(9f, 10.6f, 11.4f, 8.6f); line(11.4f, 8.6f, 13.2f, 11f) }
            Kind.SKETCH -> { line(3f, 12.6f, 5.8f, 12f); line(5.8f, 12f, 12.4f, 5.4f); line(12.4f, 5.4f, 10.6f, 3.6f); line(10.6f, 3.6f, 4f, 10.2f); line(4f, 10.2f, 3f, 12.6f) }
            Kind.MIC -> { rr(5.5f, 2.4f, 5f, 7.6f, 2.5f); line(3.6f, 7.8f, 3.6f, 9.2f); line(12.4f, 7.8f, 12.4f, 9.2f); line(3.6f, 9.2f, 5.5f, 11.4f); line(5.5f, 11.4f, 10.5f, 11.4f); line(10.5f, 11.4f, 12.4f, 9.2f); line(8f, 11.4f, 8f, 13.6f); line(5.8f, 13.6f, 10.2f, 13.6f) }
            Kind.SHARE -> { line(8f, 10.5f, 8f, 2.6f); line(5.2f, 5.2f, 8f, 2.6f); line(8f, 2.6f, 10.8f, 5.2f); line(3.2f, 8.8f, 3.2f, 13f); line(3.2f, 13f, 12.8f, 13f); line(12.8f, 13f, 12.8f, 8.8f) }
            Kind.SUN -> { canvas.drawCircle(x(8f), y(8f), 2.8f * s, p); line(8f, 2f, 8f, 3.6f); line(8f, 12.4f, 8f, 14f); line(2f, 8f, 3.6f, 8f); line(12.4f, 8f, 14f, 8f) }
            Kind.MOON -> { canvas.drawCircle(x(8f), y(8f), 4.6f * s, p); dot(9.8f, 6.4f, 2.8f) }
            Kind.ERASER -> { line(3.4f, 10.2f, 9.8f, 3.8f); line(9.8f, 3.8f, 13.2f, 7.2f); line(13.2f, 7.2f, 7.8f, 12.6f); line(7.8f, 12.6f, 3.4f, 12.6f); line(3.4f, 12.6f, 3.4f, 10.2f) }
            Kind.UNDO -> { line(4.2f, 7.4f, 10f, 7.4f); line(4.2f, 7.4f, 6.8f, 4.8f); line(4.2f, 7.4f, 6.8f, 10f); line(10f, 7.4f, 12.4f, 9.2f); line(12.4f, 9.2f, 12.4f, 12f) }
            Kind.PLAY -> { line(5.5f, 3.5f, 12.5f, 8f); line(12.5f, 8f, 5.5f, 12.5f); line(5.5f, 12.5f, 5.5f, 3.5f) }
            Kind.STOP -> rr(4.5f, 4.5f, 7f, 7f, 1.4f, true)
            Kind.INFO -> { canvas.drawCircle(x(8f), y(8f), 5.6f * s, p); line(8f, 7.4f, 8f, 11.2f); dot(8f, 5.2f, 0.75f) }
            Kind.WARN -> { line(8f, 2.6f, 13.6f, 12.8f); line(13.6f, 12.8f, 2.4f, 12.8f); line(2.4f, 12.8f, 8f, 2.6f); line(8f, 6.4f, 8f, 9.6f); dot(8f, 11.2f, 0.65f) }
            Kind.COPY -> { rr(5.2f, 5.2f, 8.2f, 8.2f, 1.5f); line(3f, 10.2f, 3f, 3f); line(3f, 3f, 10.2f, 3f) }
            Kind.SAVE_AS -> { line(8f, 2.6f, 8f, 10.4f); line(5.2f, 7.6f, 8f, 10.4f); line(8f, 10.4f, 10.8f, 7.6f); line(3f, 13f, 13f, 13f) }
            Kind.PDF -> { rr(3f, 2f, 10f, 12f, 1.8f); line(5.2f, 6.2f, 10.8f, 6.2f); line(5.2f, 9f, 9.4f, 9f); line(5.2f, 11.5f, 8f, 11.5f) }
            Kind.ALIGN_LEFT -> { line(2.8f, 4f, 13.2f, 4f); line(2.8f, 7.5f, 9.5f, 7.5f); line(2.8f, 11f, 12f, 11f) }
            Kind.ALIGN_CENTER -> { line(2.8f, 4f, 13.2f, 4f); line(4.8f, 7.5f, 11.2f, 7.5f); line(3.6f, 11f, 12.4f, 11f) }
            Kind.LINK -> { line(6.4f, 9.6f, 9.6f, 6.4f); rr(2.6f, 7.2f, 5.2f, 5.2f, 2.2f); rr(8.2f, 3.6f, 5.2f, 5.2f, 2.2f) }
            Kind.TAG -> { line(3f, 8f, 8f, 3f); line(8f, 3f, 13f, 3f); line(13f, 3f, 13f, 8f); line(13f, 8f, 8f, 13f); line(8f, 13f, 3f, 8f); dot(10.5f, 5.5f, 0.85f) }
            Kind.EDIT -> { line(3.2f, 12.8f, 5.8f, 12.2f); line(5.8f, 12.2f, 12.8f, 5.2f); line(12.8f, 5.2f, 10.8f, 3.2f); line(10.8f, 3.2f, 3.8f, 10.2f); line(3.8f, 10.2f, 3.2f, 12.8f) }
        }
    }

    fun drawable(kind: Kind, sizePx: Int, color: Int): android.graphics.drawable.Drawable =
        object : android.graphics.drawable.Drawable() {
            override fun draw(canvas: Canvas) {
                draw(canvas, kind, bounds.exactCenterX(), bounds.exactCenterY(), sizePx.toFloat(), color, (sizePx / 12f).coerceAtLeast(1.8f))
            }
            override fun getIntrinsicWidth(): Int = sizePx
            override fun getIntrinsicHeight(): Int = sizePx
            override fun setAlpha(alpha: Int) {}
            override fun setColorFilter(cf: android.graphics.ColorFilter?) {}
            @Deprecated("Deprecated in Java")
            override fun getOpacity(): Int = android.graphics.PixelFormat.TRANSLUCENT
        }
}
