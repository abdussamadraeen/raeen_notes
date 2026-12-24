package com.slate.notes

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import android.view.MotionEvent
import android.view.View
import java.io.File
import kotlin.math.abs

/**
 * Hardware-accelerated native Canvas Document Sheet matching Windows Slate `draw_rich_doc_pane` 1:1:
 * - Elevated rounded sheet card over canvasBg backdrop + Metadata strip (folder, words, min read, tags)
 * - Inline highlights, strikethrough, bold, italic, code, clickable links & WikiLinks
 * - Pipe tables with shaded bold headers & grid borders
 * - Fenced code blocks with language badge + Copy button
 * - Numbered lists, bullets, callouts, interactive task checkboxes
 * - Interactive images with 8 corner/edge resize handles, live aspect-ratio drag & floating toolbar pill
 * - Inline vector sketches (.ink.json) & voice memo players
 */
class RichNoteView(
    ctx: Context,
    private val callbacks: Callbacks,
) : View(ctx) {

    interface Callbacks {
        fun onToggleTask(lineIdx: Int)
        fun onEditNote(lineIdx: Int)
        fun onOpenLink(target: String)
        fun onCopyCode(openLineIdx: Int)
        fun onImageResizeCommit(lineIdx: Int, newWidthPx: Int)
        fun onImageAction(lineIdx: Int, action: String)
        fun onImageLongPress(lineIdx: Int)
        fun onOpenSketch(file: File)
        fun onToggleAudio(file: File)
        fun onOpenLightbox(file: File)
        fun onLongPressEditor()
    }

    private val dp = resources.displayMetrics.density
    private var theme: SlateTheme = SlateCore.getTheme("paper")
    private var doc: RichDoc = RichDoc(false, 0, 0, 0, emptyList())
    private var vaultRoot: File = ctx.filesDir
    private var noteFile: File? = null
    private var folderLabel: String = "All Notes"
    private var tags: List<String> = emptyList()
    private var playingAudioPath: String? = null
    private var selectedMediaLine: Int? = null
    private var wideSheet: Boolean = false

    private val bitmapCache = HashMap<String, Bitmap?>()
    private val sketchCache = HashMap<String, List<InkStrokeData>>()

    // Computed layout hits
    private data class LaidBlock(
        val block: RichBlock,
        val yTop: Float,
        val height: Float,
        val layout: StaticLayout?,
        val cellLayouts: List<StaticLayout>,
        val imgRect: RectF?,
        val textX: Float,
    )

    private data class ToolbarBtn(val rect: RectF, val action: String, val label: String)

    private var laidBlocks: List<LaidBlock> = emptyList()
    private var activeToolbarBtns: List<ToolbarBtn> = emptyList()
    private var lastSheetRect = RectF()
    private var totalDocH = 400f

    // Live finger/stylus resize drag state
    private var draggingLine = -1
    private var draggingHandle = -1
    private var dragStartX = 0f
    private var dragStartY = 0f
    private var dragStartW = 0f
    private var dragStartH = 0f
    private var dragLiveW = 0f
    private var downX = 0f
    private var downY = 0f
    private var lastTapTime = 0L
    private var lastTapLine = -1
    private var longPressRunnable: Runnable? = null

    private val pFill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val pStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }

    fun setState(
        theme: SlateTheme,
        doc: RichDoc,
        vaultRoot: File,
        noteFile: File?,
        folderLabel: String,
        tags: List<String>,
        playingAudioPath: String?,
        selectedMediaLine: Int? = this.selectedMediaLine,
    ) {
        this.theme = theme
        this.doc = doc
        this.vaultRoot = vaultRoot
        this.noteFile = noteFile
        this.folderLabel = folderLabel
        this.tags = tags
        this.playingAudioPath = playingAudioPath
        this.selectedMediaLine = selectedMediaLine
        bitmapCache.clear()
        sketchCache.clear()
        requestLayout()
        invalidate()
    }

    fun setPlayingAudio(path: String?) {
        playingAudioPath = path
        invalidate()
    }

    fun clearSelection() {
        selectedMediaLine = null
        invalidate()
    }

    private fun getBitmap(target: String): Bitmap? {
        if (bitmapCache.containsKey(target)) return bitmapCache[target]
        val bmp = ExportHelper.decodeBitmapSampled(ExportHelper.resolveAsset(vaultRoot, noteFile, target), 1100)
        bitmapCache[target] = bmp
        return bmp
    }

    private fun getSketch(target: String): List<InkStrokeData> {
        return sketchCache.getOrPut(target) {
            InkJsonCodec.load(ExportHelper.resolveAsset(vaultRoot, noteFile, target))
        }
    }

    private fun makeSpannable(text: String, spans: List<RichSpan>, strikeAll: Boolean, italicAll: Boolean): SpannableStringBuilder {
        val ssb = SpannableStringBuilder(text)
        val len = ssb.length
        for (sp in spans) {
            val st = sp.start.coerceIn(0, len)
            val en = (sp.start + sp.len).coerceIn(st, len)
            if (en <= st) continue
            when (sp.style) {
                "bold" -> {
                    ssb.setSpan(StyleSpan(Typeface.BOLD), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    ssb.setSpan(ForegroundColorSpan(theme.mdHeading), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "italic" -> ssb.setSpan(StyleSpan(Typeface.ITALIC), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                "strike" -> {
                    ssb.setSpan(StrikethroughSpan(), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    ssb.setSpan(ForegroundColorSpan(theme.textMuted), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "highlight" -> {
                    ssb.setSpan(BackgroundColorSpan(theme.mdHighlightBg), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "code" -> {
                    ssb.setSpan(TypefaceSpan("monospace"), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    ssb.setSpan(ForegroundColorSpan(theme.mdCode), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    ssb.setSpan(BackgroundColorSpan(theme.mdCodeBg), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                "link" -> {
                    ssb.setSpan(UnderlineSpan(), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    ssb.setSpan(ForegroundColorSpan(theme.mdLink), st, en, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
            }
        }
        if (strikeAll && len > 0) {
            ssb.setSpan(StrikethroughSpan(), 0, len, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            ssb.setSpan(ForegroundColorSpan(theme.textMuted), 0, len, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        } else if (italicAll && len > 0) {
            ssb.setSpan(StyleSpan(Typeface.ITALIC), 0, len, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        return ssb
    }

    private fun buildLayout(widthPx: Int) {
        val w = widthPx.toFloat().coerceAtLeast(180f * dp)
        wideSheet = w >= 620f * dp
        val sheetPadX = if (wideSheet) 36f * dp else 16f * dp
        val maxMeasure = 700f * dp
        val contentW = if (wideSheet) minOf(w - 110f * dp, maxMeasure) else (w - sheetPadX * 2f)
        val textX = (w - contentW) * 0.5f

        var curY = (if (wideSheet) 26f else 18f) * dp + 34f * dp // reserve Metadata Strip
        val out = ArrayList<LaidBlock>(doc.blocks.size)

        fun tp(sizeSp: Float, color: Int, bold: Boolean = false, mono: Boolean = false) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = sizeSp * dp
            this.color = color
            typeface = when {
                mono -> Typeface.MONOSPACE
                bold -> Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                else -> Typeface.DEFAULT
            }
        }

        for (b in doc.blocks) {
            when (b.kind) {
                "blank" -> {
                    val h = 11f * dp
                    out.add(LaidBlock(b, curY, h, null, emptyList(), null, textX))
                    curY += h
                }
                "divider" -> {
                    val h = 22f * dp
                    out.add(LaidBlock(b, curY, h, null, emptyList(), null, textX))
                    curY += h + 4f * dp
                }
                "code_open" -> {
                    val h = 30f * dp
                    out.add(LaidBlock(b, curY, h, null, emptyList(), null, textX))
                    curY += h
                }
                "code_close" -> {
                    val h = 14f * dp
                    out.add(LaidBlock(b, curY, h, null, emptyList(), null, textX))
                    curY += h + 8f * dp
                }
                "code_line" -> {
                    val p = tp(13f, theme.mdCode, mono = true)
                    val sl = StaticLayout.Builder.obtain(b.display, 0, b.display.length, p, (contentW - 24f * dp).toInt().coerceAtLeast(32))
                        .setLineSpacing(2f, 1.25f)
                        .build()
                    val h = sl.height.toFloat().coerceAtLeast(18f * dp)
                    out.add(LaidBlock(b, curY, h, sl, emptyList(), null, textX + 12f * dp))
                    curY += h
                }
                "table_sep" -> {
                    out.add(LaidBlock(b, curY, 2f * dp, null, emptyList(), null, textX))
                    curY += 2f * dp
                }
                "table_row" -> {
                    val cols = b.cells.size.coerceAtLeast(1)
                    val colW = contentW / cols
                    val cLayouts = ArrayList<StaticLayout>(cols)
                    var maxH = 22f * dp
                    for (cell in b.cells) {
                        val ssb = makeSpannable(cell.text, cell.spans, false, false)
                        val p = tp(14f, if (b.isHeader) theme.mdHeading else theme.text, b.isHeader)
                        val sl = StaticLayout.Builder.obtain(ssb, 0, ssb.length, p, (colW - 18f * dp).toInt().coerceAtLeast(24))
                            .setLineSpacing(1f, 1.2f)
                            .build()
                        cLayouts.add(sl)
                        if (sl.height > maxH) maxH = sl.height.toFloat()
                    }
                    val rowH = (maxH + 16f * dp).coerceAtLeast(34f * dp)
                    out.add(LaidBlock(b, curY, rowH, null, cLayouts, null, textX))
                    curY += rowH
                }
                "image" -> {
                    val bmp = getBitmap(b.target)
                    val iw = bmp?.width?.coerceAtLeast(1) ?: 640
                    val ih = bmp?.height?.coerceAtLeast(1) ?: 360
                    val targetW = if (draggingLine == b.lineIdx && draggingHandle >= 0) {
                        dragLiveW
                    } else if (b.widthPx > 0) {
                        (b.widthPx * dp).coerceIn(64f * dp, contentW)
                    } else {
                        minOf(iw * dp * 0.72f, contentW).coerceAtLeast(120f * dp)
                    }
                    val dh = (targetW * ih.toFloat() / iw.toFloat()).coerceIn(52f * dp, 500f * dp)
                    val ix = when (b.align) {
                        "center" -> textX + (contentW - targetW) * 0.5f
                        "right" -> textX + (contentW - targetW)
                        else -> textX
                    }
                    val rect = RectF(ix, curY + 6f * dp, ix + targetW, curY + 6f * dp + dh)
                    out.add(LaidBlock(b, curY + 6f * dp, dh, null, emptyList(), rect, textX))
                    curY += dh + 18f * dp
                }
                "sketch" -> {
                    val h = 196f * dp
                    val sw = minOf(contentW, 520f * dp)
                    out.add(LaidBlock(b, curY + 6f * dp, h, null, emptyList(), RectF(textX, curY + 6f * dp, textX + sw, curY + 6f * dp + h), textX))
                    curY += h + 16f * dp
                }
                "audio" -> {
                    val h = 50f * dp
                    val aw = minOf(contentW, 420f * dp)
                    out.add(LaidBlock(b, curY + 4f * dp, h, null, emptyList(), RectF(textX, curY + 4f * dp, textX + aw, curY + 4f * dp + h), textX))
                    curY += h + 14f * dp
                }
                else -> {
                    val indentPx = b.indent * 16f * dp
                    val leadPad = when (b.kind) {
                        "bullet" -> indentPx + 18f * dp
                        "numbered" -> indentPx + 24f * dp
                        "task" -> indentPx + 28f * dp
                        "quote" -> if (b.callout > 0) 32f * dp else 16f * dp
                        else -> 0f
                    }
                    val rightPad = if (b.kind == "quote") 14f * dp else 0f
                    val sz = when (b.kind) {
                        "h1" -> 26f
                        "h2" -> 19.5f
                        "h3" -> 16.5f
                        else -> 15.2f
                    }
                    val p = tp(sz, if (b.kind.startsWith("h")) theme.mdHeading else theme.text, b.kind.startsWith("h"))
                    val ssb = makeSpannable(b.display, b.spans, b.kind == "task" && b.done, b.kind == "quote")
                    val sl = StaticLayout.Builder.obtain(ssb, 0, ssb.length, p, (contentW - leadPad - rightPad).toInt().coerceAtLeast(36))
                        .setAlignment(Layout.Alignment.ALIGN_NORMAL)
                        .setLineSpacing(2f * dp, if (b.kind.startsWith("h")) 1.15f else 1.28f)
                        .build()
                    val padV = if (b.kind == "quote") 16f * dp else 0f
                    val h = sl.height.toFloat() + padV
                    out.add(LaidBlock(b, curY, h, sl, emptyList(), null, textX + leadPad))
                    curY += h + when (b.kind) {
                        "h1" -> 8f * dp
                        "h2" -> 6f * dp
                        "quote" -> 8f * dp
                        else -> 4f * dp
                    }
                }
            }
        }

        laidBlocks = out
        totalDocH = (curY + 140f * dp).coerceAtLeast(360f * dp)
        val sLeft = if (wideSheet) textX - 28f * dp else 0f
        val sRight = if (wideSheet) textX + contentW + 28f * dp else w
        lastSheetRect.set(sLeft, if (wideSheet) 10f * dp else 0f, sRight, totalDocH - 12f * dp)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        buildLayout(w)
        val minH = MeasureSpec.getSize(heightMeasureSpec)
        setMeasuredDimension(w, maxOf(totalDocH.toInt(), minH))
    }

    private fun handleCenters(r: RectF): Array<Pair<Int, Pair<Float, Float>>> = arrayOf(
        0 to (r.left to r.top),
        1 to (r.centerX() to r.top),
        2 to (r.right to r.top),
        3 to (r.right to r.centerY()),
        4 to (r.right to r.bottom),
        5 to (r.centerX() to r.bottom),
        6 to (r.left to r.bottom),
        7 to (r.left to r.centerY()),
    )

    override fun onDraw(canvas: Canvas) {
        val w = width.toFloat()
        val contentW = if (wideSheet) minOf(w - 110f * dp, 700f * dp) else (w - 32f * dp)
        val sheetContentX = (w - contentW) * 0.5f

        // 1. Canvas backdrop + Elevated rounded writing sheet
        pFill.color = theme.canvasBg
        canvas.drawRect(0f, 0f, w, height.toFloat(), pFill)
        if (wideSheet) {
            pFill.color = theme.shadow
            canvas.drawRoundRect(RectF(lastSheetRect.left + dp, lastSheetRect.top + 3f * dp, lastSheetRect.right + dp, height - 10f * dp), 14f * dp, 14f * dp, pFill)
        }
        pFill.color = theme.sheetBg
        val sheetBottom = maxOf(lastSheetRect.bottom, height - if (wideSheet) 12f * dp else 0f)
        if (wideSheet) {
            val sr = RectF(lastSheetRect.left, lastSheetRect.top, lastSheetRect.right, sheetBottom)
            canvas.drawRoundRect(sr, 14f * dp, 14f * dp, pFill)
            pStroke.color = theme.borderSubtle
            pStroke.strokeWidth = 1f * dp
            canvas.drawRoundRect(sr, 14f * dp, 14f * dp, pStroke)
        } else {
            canvas.drawRect(0f, 0f, w, height.toFloat(), pFill)
        }

        // 2. Document Metadata Strip (Folder pill + words + reading time + #tags)
        val metaY = (if (wideSheet) 26f else 18f) * dp
        val metaPaint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = 11.2f * dp
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            color = theme.textSecondary
        }
        val bw = (metaPaint.measureText(folderLabel) + 18f * dp).coerceIn(58f * dp, 160f * dp)
        val br = RectF(sheetContentX, metaY, sheetContentX + bw, metaY + 22f * dp)
        pFill.color = theme.inputBg
        canvas.drawRoundRect(br, 6f * dp, 6f * dp, pFill)
        pStroke.color = theme.borderSubtle
        pStroke.strokeWidth = 1f * dp
        canvas.drawRoundRect(br, 6f * dp, 6f * dp, pStroke)
        canvas.drawText(folderLabel, br.left + 9f * dp, br.centerY() + 4f * dp, metaPaint)

        metaPaint.typeface = Typeface.DEFAULT
        metaPaint.color = theme.textMuted
        val mins = doc.readingMins.coerceAtLeast(1)
        val tagStr = if (tags.isNotEmpty()) "  •  " + tags.take(3).joinToString(" ") { "#$it" } else ""
        canvas.drawText("${doc.wordCount} words  •  $mins min read$tagStr", br.right + 10f * dp, br.centerY() + 4f * dp, metaPaint)
        pFill.color = theme.borderSubtle
        canvas.drawRect(sheetContentX, metaY + 28f * dp, sheetContentX + contentW, metaY + 29f * dp, pFill)

        // Locked note notice
        if (doc.encrypted) {
            SlateIcons.draw(canvas, SlateIcons.Kind.LOCK, w * 0.5f, 180f * dp, 44f * dp, theme.accent, 2.2f * dp)
            val lockP = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                textSize = 18f * dp; color = theme.text; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD); textAlign = Paint.Align.CENTER
            }
            canvas.drawText("Encrypted Note", w * 0.5f, 224f * dp, lockP)
            lockP.textSize = 13.5f * dp; lockP.color = theme.textMuted; lockP.typeface = Typeface.DEFAULT
            canvas.drawText("Tap Unlock in the top toolbar to open.", w * 0.5f, 248f * dp, lockP)
            return
        }

        // 3. Draw Blocks
        var selectedImgRect: RectF? = null
        for (lb in laidBlocks) {
            val b = lb.block
            val y = lb.yTop
            when (b.kind) {
                "blank" -> {}
                "divider" -> {
                    pFill.color = theme.border
                    canvas.drawRect(sheetContentX, y + lb.height * 0.5f, sheetContentX + contentW, y + lb.height * 0.5f + dp, pFill)
                }
                "code_open" -> {
                    pFill.color = theme.tableHeaderBg
                    val r = RectF(sheetContentX, y, sheetContentX + contentW, y + lb.height)
                    canvas.drawRoundRect(r, 8f * dp, 8f * dp, pFill)
                    canvas.drawRect(sheetContentX, y + lb.height - 10f * dp, sheetContentX + contentW, y + lb.height, pFill)
                    pFill.color = theme.borderSubtle
                    canvas.drawRect(sheetContentX, y + lb.height - dp, sheetContentX + contentW, y + lb.height, pFill)
                    val lp = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                        textSize = 10.5f * dp; color = theme.textMuted; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                    }
                    canvas.drawText(b.lang.uppercase().ifEmpty { "CODE" }, sheetContentX + 12f * dp, y + 19f * dp, lp)
                    val cb = RectF(sheetContentX + contentW - 64f * dp, y + 4f * dp, sheetContentX + contentW - 8f * dp, y + lb.height - 4f * dp)
                    pFill.color = theme.surfaceBg
                    canvas.drawRoundRect(cb, 6f * dp, 6f * dp, pFill)
                    pStroke.color = theme.borderSubtle
                    canvas.drawRoundRect(cb, 6f * dp, 6f * dp, pStroke)
                    SlateIcons.draw(canvas, SlateIcons.Kind.COPY, cb.left + 13f * dp, cb.centerY(), 11f * dp, theme.textSecondary, 1.4f * dp)
                    lp.color = theme.textSecondary
                    canvas.drawText("Copy", cb.left + 22f * dp, cb.centerY() + 3.5f * dp, lp)
                }
                "code_close" -> {
                    pFill.color = theme.mdCodeBg
                    canvas.drawRoundRect(RectF(sheetContentX, y, sheetContentX + contentW, y + lb.height), 8f * dp, 8f * dp, pFill)
                    canvas.drawRect(sheetContentX, y, sheetContentX + contentW, y + 6f * dp, pFill)
                }
                "code_line" -> {
                    pFill.color = theme.mdCodeBg
                    canvas.drawRect(sheetContentX, y, sheetContentX + contentW, y + lb.height, pFill)
                    lb.layout?.let { sl ->
                        canvas.save(); canvas.translate(lb.textX, y); sl.draw(canvas); canvas.restore()
                    }
                }
                "table_sep" -> {
                    pFill.color = theme.border
                    canvas.drawRect(sheetContentX, y, sheetContentX + contentW, y + 1.5f * dp, pFill)
                }
                "table_row" -> {
                    val cols = lb.cellLayouts.size.coerceAtLeast(1)
                    val colW = contentW / cols
                    if (b.isHeader) {
                        pFill.color = theme.tableHeaderBg
                        canvas.drawRect(sheetContentX, y, sheetContentX + contentW, y + lb.height, pFill)
                    }
                    pStroke.color = theme.borderSubtle
                    pStroke.strokeWidth = 1f * dp
                    canvas.drawRect(sheetContentX, y, sheetContentX + contentW, y + lb.height, pStroke)
                    lb.cellLayouts.forEachIndexed { ci, sl ->
                        val cx = sheetContentX + ci * colW
                        if (ci > 0) canvas.drawLine(cx, y, cx, y + lb.height, pStroke)
                        canvas.save(); canvas.translate(cx + 9f * dp, y + 8f * dp); sl.draw(canvas); canvas.restore()
                    }
                }
                "image" -> {
                    val rect = lb.imgRect ?: continue
                    val bmp = getBitmap(b.target)
                    pFill.color = theme.shadow
                    canvas.drawRoundRect(RectF(rect.left + dp, rect.top + 3f * dp, rect.right + dp, rect.bottom + 3f * dp), 10f * dp, 10f * dp, pFill)
                    if (bmp != null) {
                        val path = Path().apply { addRoundRect(rect, 10f * dp, 10f * dp, Path.Direction.CW) }
                        canvas.save()
                        canvas.clipPath(path)
                        canvas.drawBitmap(bmp, null, rect, Paint(Paint.FILTER_BITMAP_FLAG))
                        canvas.restore()
                    } else {
                        pFill.color = theme.inputBg
                        canvas.drawRoundRect(rect, 10f * dp, 10f * dp, pFill)
                    }
                    val sel = selectedMediaLine == b.lineIdx
                    pStroke.color = if (sel) theme.accent else theme.border
                    pStroke.strokeWidth = (if (sel) 2.2f else 1f) * dp
                    canvas.drawRoundRect(rect, 10f * dp, 10f * dp, pStroke)
                    if (sel) selectedImgRect = rect
                }
                "sketch" -> {
                    val rect = lb.imgRect ?: continue
                    pFill.color = theme.surfaceBg
                    canvas.drawRoundRect(rect, 10f * dp, 10f * dp, pFill)
                    pStroke.color = theme.border
                    pStroke.strokeWidth = 1f * dp
                    canvas.drawRoundRect(rect, 10f * dp, 10f * dp, pStroke)
                    val strokes = getSketch(b.target)
                    val scale = minOf(rect.width() / 740f, (rect.height() - 16f * dp) / 420f)
                    val sp = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND }
                    canvas.save()
                    canvas.clipRect(rect)
                    for (st in strokes) {
                        if (st.points.size < 2) continue
                        sp.color = (st.colorRgb and 0xFFFFFF) or (((st.alpha * 255f).toInt().coerceIn(0, 255)) shl 24)
                        sp.strokeWidth = (st.width * scale).coerceAtLeast(1.4f * dp)
                        val pth = Path()
                        pth.moveTo(rect.left + 8f * dp + st.points[0].first * scale, rect.top + 8f * dp + st.points[0].second * scale)
                        for (i in 1 until st.points.size) {
                            pth.lineTo(rect.left + 8f * dp + st.points[i].first * scale, rect.top + 8f * dp + st.points[i].second * scale)
                        }
                        canvas.drawPath(pth, sp)
                    }
                    canvas.restore()
                }
                "audio" -> {
                    val rect = lb.imgRect ?: continue
                    val file = ExportHelper.resolveAsset(vaultRoot, noteFile, b.target)
                    val playing = playingAudioPath == file.absolutePath
                    pFill.color = theme.inputBg
                    canvas.drawRoundRect(rect, 12f * dp, 12f * dp, pFill)
                    pStroke.color = if (playing) theme.accent else theme.borderSubtle
                    pStroke.strokeWidth = 1f * dp
                    canvas.drawRoundRect(rect, 12f * dp, 12f * dp, pStroke)
                    pFill.color = theme.accent
                    canvas.drawCircle(rect.left + 25f * dp, rect.centerY(), 15f * dp, pFill)
                    SlateIcons.draw(canvas, if (playing) SlateIcons.Kind.STOP else SlateIcons.Kind.PLAY, rect.left + 25f * dp, rect.centerY(), 13f * dp, Color.WHITE, 1.8f * dp)
                    val lp = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 13f * dp; color = theme.text; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD) }
                    canvas.drawText(b.label, rect.left + 48f * dp, rect.centerY() + 4.5f * dp, lp)
                }
                else -> {
                    if (b.kind == "quote") {
                        val barCol = if (b.callout == 2) theme.warn else theme.accent
                        val wash = if (b.callout == 2) 0x1AF59E0B else if (b.callout == 1) theme.accentSoft else theme.mdQuoteBg
                        pFill.color = wash
                        canvas.drawRoundRect(RectF(sheetContentX, y, sheetContentX + contentW, y + lb.height), 8f * dp, 8f * dp, pFill)
                        pFill.color = barCol
                        canvas.drawRoundRect(RectF(sheetContentX, y + 4f * dp, sheetContentX + 3.5f * dp, y + lb.height - 4f * dp), 2f * dp, 2f * dp, pFill)
                        if (b.callout > 0) {
                            SlateIcons.draw(canvas, if (b.callout == 2) SlateIcons.Kind.WARN else SlateIcons.Kind.INFO, sheetContentX + 17f * dp, y + lb.height * 0.5f, 14f * dp, barCol, 1.7f * dp)
                        }
                    } else if (b.kind == "task") {
                        val bx = sheetContentX + b.indent * 16f * dp
                        val by = y + 3f * dp
                        val r = RectF(bx, by, bx + 18f * dp, by + 18f * dp)
                        if (b.done) {
                            pFill.color = theme.success
                            canvas.drawRoundRect(r, 5f * dp, 5f * dp, pFill)
                            SlateIcons.draw(canvas, SlateIcons.Kind.CHECK, r.centerX(), r.centerY(), 11.5f * dp, Color.WHITE, 2f * dp)
                        } else {
                            pStroke.color = theme.textMuted
                            pStroke.strokeWidth = 1.5f * dp
                            canvas.drawRoundRect(r, 5f * dp, 5f * dp, pStroke)
                        }
                    } else if (b.kind == "bullet") {
                        pFill.color = theme.accent
                        canvas.drawCircle(sheetContentX + b.indent * 16f * dp + 6f * dp, y + 12f * dp, 2.8f * dp, pFill)
                    } else if (b.kind == "numbered") {
                        val np = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                            textSize = 14.5f * dp; color = theme.accent; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD); textAlign = Paint.Align.RIGHT
                        }
                        canvas.drawText("${b.num}.", sheetContentX + b.indent * 16f * dp + 18f * dp, y + 16.5f * dp, np)
                    }
                    val padTop = if (b.kind == "quote") 8f * dp else 0f
                    lb.layout?.let { sl ->
                        canvas.save(); canvas.translate(lb.textX, y + padTop); sl.draw(canvas); canvas.restore()
                    }
                }
            }
        }

        // 4. Draw 8 interactive resize handles + Floating Image Context Pill on top!
        activeToolbarBtns = emptyList()
        selectedImgRect?.let { r ->
            for ((_, pt) in handleCenters(r)) {
                val hr = RectF(pt.first - 5.5f * dp, pt.second - 5.5f * dp, pt.first + 5.5f * dp, pt.second + 5.5f * dp)
                pFill.color = Color.WHITE
                canvas.drawRoundRect(hr, 2.5f * dp, 2.5f * dp, pFill)
                pStroke.color = theme.accent
                pStroke.strokeWidth = 1.8f * dp
                canvas.drawRoundRect(hr, 2.5f * dp, 2.5f * dp, pStroke)
            }
            val specs = listOf(
                Triple("small", "S", 28f),
                Triple("medium", "M", 28f),
                Triple("large", "L", 28f),
                Triple("full", "Full", 38f),
                Triple("align_left", "", 28f),
                Triple("align_center", "", 28f),
                Triple("copy", "", 28f),
                Triple("save", "", 28f),
                Triple("delete", "", 28f),
            )
            val gap = 2f * dp
            val pad = 5f * dp
            val innerW = specs.sumOf { (it.third * dp).toDouble() }.toFloat() + gap * (specs.size - 1)
            val pillW = innerW + pad * 2f
            val pillH = 34f * dp
            val px = (r.centerX() - pillW * 0.5f).coerceIn(8f * dp, (w - pillW - 8f * dp).coerceAtLeast(8f * dp))
            val py = if (r.top > 48f * dp) r.top - pillH - 10f * dp else r.bottom + 10f * dp
            val pr = RectF(px, py, px + pillW, py + pillH)
            pFill.color = theme.shadow
            canvas.drawRoundRect(RectF(pr.left + dp, pr.top + 3f * dp, pr.right + dp, pr.bottom + 3f * dp), 10f * dp, 10f * dp, pFill)
            pFill.color = theme.overlayBg
            canvas.drawRoundRect(pr, 10f * dp, 10f * dp, pFill)
            pStroke.color = theme.overlayBorder
            pStroke.strokeWidth = 1f * dp
            canvas.drawRoundRect(pr, 10f * dp, 10f * dp, pStroke)

            var bx = pr.left + pad
            val btns = ArrayList<ToolbarBtn>(specs.size)
            val tpBtn = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                textSize = 11.5f * dp; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD); textAlign = Paint.Align.CENTER
            }
            for ((act, lbl, bwDp) in specs) {
                val br = RectF(bx, pr.top + 4f * dp, bx + bwDp * dp, pr.bottom - 4f * dp)
                btns.add(ToolbarBtn(br, act, lbl))
                val col = if (act == "delete") theme.danger else theme.textSecondary
                if (lbl.isNotEmpty()) {
                    tpBtn.color = col
                    canvas.drawText(lbl, br.centerX(), br.centerY() + 4f * dp, tpBtn)
                } else {
                    val ik = when (act) {
                        "align_left" -> SlateIcons.Kind.ALIGN_LEFT
                        "align_center" -> SlateIcons.Kind.ALIGN_CENTER
                        "copy" -> SlateIcons.Kind.COPY
                        "save" -> SlateIcons.Kind.SAVE_AS
                        else -> SlateIcons.Kind.TRASH
                    }
                    SlateIcons.draw(canvas, ik, br.centerX(), br.centerY(), 14f * dp, col, 1.7f * dp)
                }
                bx += bwDp * dp + gap
            }
            activeToolbarBtns = btns
        }
    }

    override fun onTouchEvent(ev: MotionEvent): Boolean {
        val x = ev.x
        val y = ev.y
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = x; downY = y
                // 1. Check active resize handles BEFORE anything else (generous touch radius 20dp!)
                selectedMediaLine?.let { selLine ->
                    laidBlocks.find { it.block.lineIdx == selLine }?.imgRect?.let { r ->
                        for ((hid, pt) in handleCenters(r)) {
                            if (abs(x - pt.first) <= 20f * dp && abs(y - pt.second) <= 20f * dp) {
                                parent.requestDisallowInterceptTouchEvent(true)
                                draggingLine = selLine
                                draggingHandle = hid
                                dragStartX = x; dragStartY = y
                                dragStartW = r.width(); dragStartH = r.height(); dragLiveW = r.width()
                                return true
                            }
                        }
                    }
                }
                // Schedule long-press menu
                longPressRunnable?.let { removeCallbacks(it) }
                longPressRunnable = Runnable {
                    val imgHit = laidBlocks.firstOrNull { it.block.kind == "image" && it.imgRect?.contains(downX, downY) == true }
                    if (imgHit != null) {
                        selectedMediaLine = imgHit.block.lineIdx
                        invalidate()
                        callbacks.onImageLongPress(imgHit.block.lineIdx)
                    } else {
                        callbacks.onLongPressEditor()
                    }
                }.also { postDelayed(it, 480L) }
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (draggingHandle >= 0) {
                    val dx = x - dragStartX
                    val dy = y - dragStartY
                    val invRatio = dragStartW.coerceAtLeast(1f) / dragStartH.coerceAtLeast(1f)
                    val align = laidBlocks.find { it.block.lineIdx == draggingLine }?.block?.align ?: "left"
                    val mult = if (align == "center") 2f else 1f
                    val dw = when (draggingHandle) {
                        2, 3, 4 -> dx * mult
                        0, 6, 7 -> -dx * mult
                        5 -> dy * invRatio
                        1 -> -dy * invRatio
                        else -> dx
                    }
                    val maxW = if (wideSheet) minOf(width - 110f * dp, 700f * dp) else (width - 32f * dp)
                    dragLiveW = (dragStartW + dw).coerceIn(72f * dp, maxW)
                    buildLayout(width)
                    invalidate()
                    return true
                }
                if (abs(x - downX) > 10f * dp || abs(y - downY) > 10f * dp) {
                    longPressRunnable?.let { removeCallbacks(it) }
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                longPressRunnable?.let { removeCallbacks(it) }
                if (draggingHandle >= 0) {
                    val finalLine = draggingLine
                    val finalWidthDp = (dragLiveW / dp).toInt().coerceAtLeast(72)
                    draggingHandle = -1; draggingLine = -1
                    callbacks.onImageResizeCommit(finalLine, finalWidthDp)
                    return true
                }
                if (abs(x - downX) <= 14f * dp && abs(y - downY) <= 14f * dp) {
                    handleTap(x, y)
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                longPressRunnable?.let { removeCallbacks(it) }
                draggingHandle = -1; draggingLine = -1
                return true
            }
        }
        return super.onTouchEvent(ev)
    }

    private fun handleTap(x: Float, y: Float) {
        // 1. Floating image toolbar buttons
        selectedMediaLine?.let { selLine ->
            for (btn in activeToolbarBtns) {
                if (btn.rect.contains(x, y)) {
                    callbacks.onImageAction(selLine, btn.action)
                    return
                }
            }
        }

        // 2. Hit test laid blocks
        for (lb in laidBlocks) {
            val b = lb.block
            if (y < lb.yTop - 4f * dp || y > lb.yTop + lb.height + 6f * dp) continue
            when (b.kind) {
                "image" -> {
                    val r = lb.imgRect ?: continue
                    if (x in r.left..r.right) {
                        val now = System.currentTimeMillis()
                        if (lastTapLine == b.lineIdx && now - lastTapTime < 350L) {
                            callbacks.onOpenLightbox(ExportHelper.resolveAsset(vaultRoot, noteFile, b.target))
                        } else {
                            selectedMediaLine = b.lineIdx
                            invalidate()
                        }
                        lastTapTime = now; lastTapLine = b.lineIdx
                        return
                    }
                }
                "sketch" -> {
                    if (lb.imgRect?.contains(x, y) == true) {
                        callbacks.onOpenSketch(ExportHelper.resolveAsset(vaultRoot, noteFile, b.target))
                        return
                    }
                }
                "audio" -> {
                    if (lb.imgRect?.contains(x, y) == true) {
                        callbacks.onToggleAudio(ExportHelper.resolveAsset(vaultRoot, noteFile, b.target))
                        return
                    }
                }
                "code_open" -> {
                    val w = width.toFloat()
                    val contentW = if (wideSheet) minOf(w - 110f * dp, 700f * dp) else (w - 32f * dp)
                    val sx = (w - contentW) * 0.5f
                    if (x >= sx + contentW - 72f * dp) {
                        callbacks.onCopyCode(b.lineIdx)
                        return
                    }
                }
                "task" -> {
                    val contentW = if (wideSheet) minOf(width - 110f * dp, 700f * dp) else (width - 32f * dp)
                    val sx = (width - contentW) * 0.5f
                    val cbLeft = sx + b.indent * 16f * dp - 10f * dp
                    if (x in cbLeft..(cbLeft + 40f * dp)) {
                        selectedMediaLine = null
                        callbacks.onToggleTask(b.lineIdx)
                        return
                    }
                }
            }
            // Check link spans inside paragraph
            lb.layout?.let { sl ->
                val relX = (x - lb.textX).coerceAtLeast(0f)
                val relY = (y - lb.yTop).coerceAtLeast(0f)
                val line = sl.getLineForVertical(relY.toInt().coerceIn(0, sl.height))
                val off = sl.getOffsetForHorizontal(line, relX)
                val link = b.spans.firstOrNull { it.style == "link" && !it.target.isNullOrEmpty() && off >= it.start && off <= it.start + it.len }
                if (link != null) {
                    callbacks.onOpenLink(link.target!!)
                    return
                }
            }
            selectedMediaLine = null
            invalidate()
            callbacks.onEditNote(b.lineIdx)
            return
        }
        selectedMediaLine = null
        invalidate()
        callbacks.onEditNote(doc.bodyStartLine)
    }
}
