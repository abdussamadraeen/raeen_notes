package com.slate.notes

import android.app.Dialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

data class InkStrokeData(
    val colorRgb: Int,
    val width: Float,
    val alpha: Float,
    val points: MutableList<Pair<Float, Float>>,
)

object InkJsonCodec {
    val PALETTE = intArrayOf(
        0xEDF0F7, 0x5B9DFF, 0x3CD19B, 0xF5BA4A, 0xF47891, 0xA689FA
    )

    fun load(file: File): MutableList<InkStrokeData> {
        if (!file.exists()) return mutableListOf()
        return runCatching {
            val root = JSONObject(file.readText(Charsets.UTF_8))
            val arr = root.optJSONArray("strokes") ?: return mutableListOf()
            val out = mutableListOf<InkStrokeData>()
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                val color = o.optInt("color", 0x5B9DFF)
                val width = o.optDouble("width", 2.6).toFloat()
                val alpha = o.optDouble("alpha", 1.0).toFloat()
                val ptsArr = o.optJSONArray("pts") ?: continue
                val pts = mutableListOf<Pair<Float, Float>>()
                for (j in 0 until ptsArr.length()) {
                    val p = ptsArr.getJSONArray(j)
                    if (p.length() >= 2) {
                        pts.add(p.getDouble(0).toFloat() to p.getDouble(1).toFloat())
                    }
                }
                if (pts.isNotEmpty()) out.add(InkStrokeData(color, width, alpha, pts))
            }
            out
        }.getOrElse { mutableListOf() }
    }

    fun encode(strokes: List<InkStrokeData>): String {
        val arr = JSONArray()
        for (s in strokes) {
            val pts = JSONArray()
            for ((px, py) in s.points) {
                pts.put(JSONArray().put(px.toDouble()).put(py.toDouble()))
            }
            arr.put(
                JSONObject()
                    .put("color", s.colorRgb)
                    .put("width", s.width.toDouble())
                    .put("alpha", s.alpha.toDouble())
                    .put("pts", pts)
            )
        }
        return JSONObject().put("version", 1).put("strokes", arr).toString()
    }

    fun saveToVault(vaultRoot: File, existing: File?, strokes: List<InkStrokeData>): Pair<File, String> {
        val target = existing ?: run {
            val assets = File(vaultRoot, "assets").apply { mkdirs() }
            val stamp = SimpleDateFormat("yyyyMMdd-HHmm-SSS", Locale.US).format(Date())
            File(assets, "sketch-$stamp.ink.json")
        }
        target.writeText(encode(strokes), Charsets.UTF_8)
        return target to "assets/${target.name}"
    }
}

class SketchDialog(
    ctx: Context,
    private val theme: SlateTheme,
    private val vaultRoot: File,
    private val existingFile: File?,
    private val onSaved: (File, String) -> Unit,
) : Dialog(ctx) {

    private var tool = 0 // 0=pen, 1=highlighter, 2=eraser
    private var colorRgb = if (theme.isDark) 0x5B9DFF else 0x2B63E5
    private var paper = 0 // 0=dot grid, 1=ruled, 2=blank
    private val strokes = existingFile?.let { InkJsonCodec.load(it) } ?: mutableListOf()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)

        val dp = context.resources.displayMetrics.density
        fun d(v: Int) = (v * dp).toInt()

        val root = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(theme.overlayBg)
            setPadding(d(16), d(14), d(16), d(14))
        }

        // Header
        val header = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val titleTv = TextView(context).apply {
            text = if (existingFile != null) "Edit Sketch" else "Draw Sketch"
            textSize = 18f
            paint.isFakeBoldText = true
            setTextColor(theme.text)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val cancelBtn = makePill("Cancel", theme.textSecondary, theme.surfaceBg) { dismiss() }
        val saveBtn = makePill("Save", Color.WHITE, theme.accent) {
            if (strokes.isNotEmpty() || existingFile != null) {
                val (f, rel) = InkJsonCodec.saveToVault(vaultRoot, existingFile, strokes)
                onSaved(f, rel)
            }
            dismiss()
        }
        header.addView(titleTv)
        header.addView(cancelBtn, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = d(8) })
        header.addView(saveBtn)
        root.addView(header)

        // Canvas matching Windows 740x420 virtual coordinate space so sketches sync 1:1!
        val canvasView = object : View(context) {
            private var active: InkStrokeData? = null
            private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeCap = Paint.Cap.ROUND
                strokeJoin = Paint.Join.ROUND
            }
            private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG)
            private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = theme.dotGrid }

            private fun toVirtual(ex: Float, ey: Float): Pair<Float, Float> {
                val sx = 740f / width.coerceAtLeast(1)
                val sy = 420f / height.coerceAtLeast(1)
                val s = maxOf(sx, sy)
                val ox = (width - 740f / s) * 0.5f
                val oy = (height - 420f / s) * 0.5f
                return ((ex - ox) * s) to ((ey - oy) * s)
            }

            override fun onDraw(canvas: Canvas) {
                val rad = 14f * dp
                bgPaint.color = theme.sheetBg
                canvas.drawRoundRect(RectF(0f, 0f, width.toFloat(), height.toFloat()), rad, rad, bgPaint)
                bgPaint.color = theme.border
                bgPaint.style = Paint.Style.STROKE
                bgPaint.strokeWidth = 1f * dp
                canvas.drawRoundRect(RectF(1f, 1f, width - 1f, height - 1f), rad, rad, bgPaint)
                bgPaint.style = Paint.Style.FILL

                if (paper == 0) {
                    val step = 22f * dp
                    var gx = step
                    while (gx < width - 8f) {
                        var gy = step
                        while (gy < height - 8f) {
                            canvas.drawCircle(gx, gy, 1.4f * dp, gridPaint)
                            gy += step
                        }
                        gx += step
                    }
                } else if (paper == 1) {
                    val step = 28f * dp
                    gridPaint.strokeWidth = 1f * dp
                    var gy = step
                    while (gy < height - 8f) {
                        canvas.drawLine(16f * dp, gy, width - 16f * dp, gy, gridPaint)
                        gy += step
                    }
                }

                val scale = minOf(width / 740f, height / 420f)
                val ox = (width - 740f * scale) * 0.5f
                val oy = (height - 420f * scale) * 0.5f
                fun drawStroke(st: InkStrokeData) {
                    if (st.points.isEmpty()) return
                    paint.color = (st.colorRgb and 0xFFFFFF) or (((st.alpha * 255f).toInt().coerceIn(0, 255)) shl 24)
                    paint.strokeWidth = (st.width * scale).coerceAtLeast(1.8f * dp)
                    val path = Path()
                    val first = st.points[0]
                    path.moveTo(ox + first.first * scale, oy + first.second * scale)
                    for (i in 1 until st.points.size) {
                        val pt = st.points[i]
                        path.lineTo(ox + pt.first * scale, oy + pt.second * scale)
                    }
                    if (st.points.size == 1) {
                        canvas.drawPoint(ox + first.first * scale, oy + first.second * scale, paint)
                    } else {
                        canvas.drawPath(path, paint)
                    }
                }
                for (st in strokes) drawStroke(st)
                active?.let { drawStroke(it) }
            }

            override fun onTouchEvent(ev: MotionEvent): Boolean {
                val (vx, vy) = toVirtual(ev.x, ev.y)
                when (ev.actionMasked) {
                    MotionEvent.ACTION_DOWN -> {
                        parent.requestDisallowInterceptTouchEvent(true)
                        if (tool == 2) {
                            eraseNear(vx, vy)
                        } else {
                            val w = if (tool == 1) 14f else 2.8f
                            val a = if (tool == 1) 0.28f else 1f
                            active = InkStrokeData(colorRgb, w, a, mutableListOf(vx to vy))
                        }
                        invalidate()
                        return true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        if (tool == 2) {
                            eraseNear(vx, vy)
                        } else {
                            active?.points?.let { pts ->
                                val last = pts.lastOrNull()
                                if (last == null || (vx - last.first) * (vx - last.first) + (vy - last.second) * (vy - last.second) >= 6f) {
                                    pts.add(vx to vy)
                                }
                            }
                        }
                        invalidate()
                        return true
                    }
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                        active?.let { if (it.points.isNotEmpty()) strokes.add(it) }
                        active = null
                        invalidate()
                        return true
                    }
                }
                return super.onTouchEvent(ev)
            }

            private fun eraseNear(nx: Float, ny: Float) {
                val r2 = 24f * 24f
                strokes.removeAll { st ->
                    st.points.any { (px, py) -> (px - nx) * (px - nx) + (py - ny) * (py - ny) <= r2 }
                }
            }
        }
        root.addView(canvasView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, d(360)).apply {
            topMargin = d(12)
            bottomMargin = d(12)
        })

        // Tool + Color + Paper controls
        val bar = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val toolNames = listOf("Pen", "Highlight", "Eraser")
        val toolBtns = mutableListOf<TextView>()
        fun refreshTools() {
            toolBtns.forEachIndexed { idx, tv ->
                val bg = GradientDrawable().apply {
                    cornerRadius = 8f * dp
                    setColor(if (idx == tool) theme.accentSoft else theme.inputBg)
                    setStroke((1f * dp).toInt(), if (idx == tool) theme.accent else theme.borderSubtle)
                }
                tv.background = bg
                tv.setTextColor(if (idx == tool) theme.accent else theme.textSecondary)
            }
        }
        toolNames.forEachIndexed { idx, name ->
            val tv = makePill(name, theme.textSecondary, theme.inputBg) {
                tool = idx
                refreshTools()
            }
            toolBtns.add(tv)
            bar.addView(tv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = d(6) })
        }
        refreshTools()

        bar.addView(makePill("Undo", theme.textSecondary, theme.inputBg) {
            if (strokes.isNotEmpty()) strokes.removeAt(strokes.lastIndex)
            canvasView.invalidate()
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = d(6) })

        bar.addView(makePill("Paper", theme.textSecondary, theme.inputBg) {
            paper = (paper + 1) % 3
            canvasView.invalidate()
        })
        root.addView(bar)

        val colorsRow = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, d(10), 0, 0)
        }
        val swatches = mutableListOf<View>()
        fun refreshSwatches() {
            swatches.forEachIndexed { idx, v ->
                val rgb = InkJsonCodec.PALETTE[idx]
                v.background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor((0xFF shl 24) or rgb)
                    setStroke(if (rgb == colorRgb) (3f * dp).toInt() else (1f * dp).toInt(), if (rgb == colorRgb) theme.accent else theme.border)
                }
            }
        }
        InkJsonCodec.PALETTE.forEach { rgb ->
            val sw = View(context).apply {
                setOnClickListener {
                    colorRgb = rgb
                    if (tool == 2) tool = 0
                    refreshTools()
                    refreshSwatches()
                }
            }
            swatches.add(sw)
            colorsRow.addView(sw, LinearLayout.LayoutParams(d(28), d(28)).apply { marginEnd = d(10) })
        }
        refreshSwatches()
        colorsRow.addView(View(context), LinearLayout.LayoutParams(0, 1, 1f))
        colorsRow.addView(makePill("Clear", theme.danger, theme.inputBg) {
            strokes.clear()
            canvasView.invalidate()
        })
        root.addView(colorsRow)

        setContentView(root)
        window?.setLayout(
            (context.resources.displayMetrics.widthPixels * 0.94f).toInt(),
            ViewGroup.LayoutParams.WRAP_CONTENT
        )
        window?.setBackgroundDrawable(GradientDrawable().apply {
            cornerRadius = 18f * dp
            setColor(theme.overlayBg)
            setStroke((1f * dp).toInt(), theme.overlayBorder)
        })
    }

    private fun makePill(label: String, fg: Int, bg: Int, onClick: () -> Unit): TextView {
        val dp = context.resources.displayMetrics.density
        return TextView(context).apply {
            text = label
            textSize = 13f
            setTextColor(fg)
            setPadding((12 * dp).toInt(), (7 * dp).toInt(), (12 * dp).toInt(), (7 * dp).toInt())
            background = GradientDrawable().apply {
                cornerRadius = 8f * dp
                setColor(bg)
                setStroke((1f * dp).toInt(), theme.borderSubtle)
            }
            setOnClickListener { onClick() }
        }
    }
}
