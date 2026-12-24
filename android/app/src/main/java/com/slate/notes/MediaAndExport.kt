package com.slate.notes

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.pdf.PdfDocument
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.net.Uri
import android.os.Build
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class VoiceMemoHelper(private val ctx: Context) {
    private var recorder: MediaRecorder? = null
    private var player: MediaPlayer? = null
    var recordingFile: File? = null
        private set
    var playingPath: String? = null
        private set

    fun startRecording(vaultRoot: File): String {
        val assets = File(vaultRoot, "assets").apply { mkdirs() }
        val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
        val file = File(assets, "voice-$stamp.m4a")
        val mr = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            MediaRecorder(ctx)
        } else {
            @Suppress("DEPRECATION")
            MediaRecorder()
        }
        mr.setAudioSource(MediaRecorder.AudioSource.MIC)
        mr.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
        mr.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
        mr.setAudioEncodingBitRate(96000)
        mr.setAudioSamplingRate(44100)
        mr.setOutputFile(file.absolutePath)
        mr.prepare()
        mr.start()
        recorder = mr
        recordingFile = file
        return file.name
    }

    fun stopRecording(): String? {
        val f = recordingFile
        runCatching {
            recorder?.stop()
            recorder?.release()
        }
        recorder = null
        recordingFile = null
        return f?.let { "assets/${it.name}" }
    }

    fun togglePlay(file: File, onDone: () -> Unit): Boolean {
        if (playingPath == file.absolutePath) {
            stopPlay()
            return false
        }
        stopPlay()
        if (!file.exists()) return false
        return runCatching {
            val mp = MediaPlayer().apply {
                setDataSource(file.absolutePath)
                prepare()
                setOnCompletionListener {
                    playingPath = null
                    it.release()
                    player = null
                    onDone()
                }
                start()
            }
            player = mp
            playingPath = file.absolutePath
            true
        }.getOrDefault(false)
    }

    fun stopPlay() {
        runCatching {
            player?.stop()
            player?.release()
        }
        player = null
        playingPath = null
    }
}

object ExportHelper {
    fun resolveAsset(vaultRoot: File, noteFile: File?, target: String): File {
        val clean = target.trim().replace('/', File.separatorChar)
        val abs = File(clean)
        if (abs.isAbsolute && abs.exists()) return abs
        noteFile?.parentFile?.let { dir ->
            val rel = File(dir, clean)
            if (rel.exists()) return rel
        }
        val rootCand = File(vaultRoot, clean)
        if (rootCand.exists()) return rootCand
        return File(File(vaultRoot, "assets"), File(clean).name)
    }

    fun decodeBitmapSampled(file: File, maxDim: Int = 1400): Bitmap? {
        if (!file.exists()) return null
        return runCatching {
            val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(file.absolutePath, opts)
            var sample = 1
            while (opts.outWidth / sample > maxDim || opts.outHeight / sample > maxDim) sample *= 2
            BitmapFactory.decodeFile(file.absolutePath, BitmapFactory.Options().apply { inSampleSize = sample })
        }.getOrNull()
    }

    /** Multi-page US Letter PDF 1.4 generated natively via Android `PdfDocument`. */
    fun exportNotePdf(
        ctx: Context,
        markdown: String,
        title: String,
        noteFile: File?,
        vaultRoot: File,
    ): File {
        val theme = SlateCore.getTheme("paper")
        val doc = SlateCore.parseRichDoc(markdown)
        val pageW = 612
        val pageH = 792
        val mx = 52f
        val cw = pageW - mx * 2f
        val topY = 48f
        val bottomLimit = pageH - 54f

        val pdf = PdfDocument()
        var pageNum = 1
        var page = pdf.startPage(PdfDocument.PageInfo.Builder(pageW, pageH, pageNum).create())
        var c = page.canvas
        var y = topY

        val bgP = Paint(Paint.ANTI_ALIAS_FLAG)
        fun drawPageBase() {
            bgP.color = Color.WHITE
            c.drawRect(0f, 0f, pageW.toFloat(), pageH.toFloat(), bgP)
        }
        drawPageBase()

        fun ensureSpace(need: Float) {
            if (y + need > bottomLimit) {
                val foot = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                    color = theme.textMuted
                    textSize = 8.5f
                }
                c.drawText("Page $pageNum  •  Slate", pageW - mx - 76f, pageH - 28f, foot)
                pdf.finishPage(page)
                pageNum++
                page = pdf.startPage(PdfDocument.PageInfo.Builder(pageW, pageH, pageNum).create())
                c = page.canvas
                drawPageBase()
                y = topY
            }
        }

        fun makeTp(size: Float, color: Int, bold: Boolean = false, italic: Boolean = false, mono: Boolean = false): TextPaint =
            TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                textSize = size
                this.color = color
                typeface = when {
                    mono -> Typeface.MONOSPACE
                    bold && italic -> Typeface.create(Typeface.DEFAULT, Typeface.BOLD_ITALIC)
                    bold -> Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                    italic -> Typeface.create(Typeface.DEFAULT, Typeface.ITALIC)
                    else -> Typeface.DEFAULT
                }
            }

        fun layoutOf(text: String, tp: TextPaint, width: Int): StaticLayout =
            StaticLayout.Builder.obtain(text, 0, text.length, tp, width.coerceAtLeast(24))
                .setAlignment(Layout.Alignment.ALIGN_NORMAL)
                .setLineSpacing(2f, 1.15f)
                .build()

        // Metadata header
        val metaTp = makeTp(8.5f, theme.textMuted)
        c.drawText("${doc.wordCount} words  •  ${doc.readingMins.coerceAtLeast(1)} min read", mx, y + 8f, metaTp)
        y += 20f
        bgP.color = theme.borderSubtle
        c.drawRect(mx, y, mx + cw, y + 1f, bgP)
        y += 14f

        for (b in doc.blocks) {
            when (b.kind) {
                "blank" -> y += 8f
                "divider" -> {
                    ensureSpace(16f)
                    bgP.color = theme.border
                    c.drawRect(mx, y + 7f, mx + cw, y + 8f, bgP)
                    y += 16f
                }
                "h1", "h2", "h3", "prose" -> {
                    val sz = when (b.kind) { "h1" -> 22f; "h2" -> 15.5f; "h3" -> 13f; else -> 10.5f }
                    val tp = makeTp(sz, if (b.kind.startsWith("h")) theme.mdHeading else theme.text, b.kind.startsWith("h"))
                    val sl = layoutOf(b.display, tp, cw.toInt())
                    ensureSpace(sl.height + 8f)
                    c.save(); c.translate(mx, y); sl.draw(c); c.restore()
                    y += sl.height + if (b.kind == "h1") 10f else 6f
                }
                "bullet" -> {
                    val ind = b.indent * 12f
                    val sl = layoutOf(b.display, makeTp(10.5f, theme.text), (cw - ind - 14f).toInt())
                    ensureSpace(sl.height + 5f)
                    bgP.color = theme.accent
                    c.drawCircle(mx + ind + 4f, y + 7f, 2f, bgP)
                    c.save(); c.translate(mx + ind + 14f, y); sl.draw(c); c.restore()
                    y += sl.height + 4f
                }
                "numbered" -> {
                    val ind = b.indent * 12f
                    val sl = layoutOf(b.display, makeTp(10.5f, theme.text), (cw - ind - 18f).toInt())
                    ensureSpace(sl.height + 5f)
                    c.drawText("${b.num}.", mx + ind, y + 10.5f, makeTp(10f, theme.accent, bold = true))
                    c.save(); c.translate(mx + ind + 18f, y); sl.draw(c); c.restore()
                    y += sl.height + 4f
                }
                "task" -> {
                    val ind = b.indent * 12f
                    val tp = makeTp(10.5f, if (b.done) theme.textMuted else theme.text).apply {
                        isStrikeThruText = b.done
                    }
                    val sl = layoutOf(b.display, tp, (cw - ind - 18f).toInt())
                    ensureSpace(sl.height + 6f)
                    val bx = mx + ind
                    val r = RectF(bx, y + 1.5f, bx + 10f, y + 11.5f)
                    if (b.done) {
                        bgP.color = theme.success
                        c.drawRoundRect(r, 2.5f, 2.5f, bgP)
                        SlateIcons.draw(c, SlateIcons.Kind.CHECK, bx + 5f, y + 6.5f, 7f, Color.WHITE, 1.3f)
                    } else {
                        val st = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = 1f; color = theme.textMuted }
                        c.drawRoundRect(r, 2.5f, 2.5f, st)
                    }
                    c.save(); c.translate(mx + ind + 18f, y); sl.draw(c); c.restore()
                    y += sl.height + 5f
                }
                "quote" -> {
                    val sl = layoutOf(b.display, makeTp(10f, theme.text, italic = true), (cw - 24f).toInt())
                    ensureSpace(sl.height + 14f)
                    bgP.color = if (b.callout == 2) 0x1AF59E0B else if (b.callout == 1) theme.accentSoft else theme.mdQuoteBg
                    c.drawRoundRect(RectF(mx, y, mx + cw, y + sl.height + 10f), 4f, 4f, bgP)
                    bgP.color = if (b.callout == 2) theme.warn else theme.accent
                    c.drawRoundRect(RectF(mx, y + 2f, mx + 2.5f, y + sl.height + 8f), 1.5f, 1.5f, bgP)
                    c.save(); c.translate(mx + 12f, y + 5f); sl.draw(c); c.restore()
                    y += sl.height + 14f
                }
                "code_line" -> {
                    val sl = layoutOf(b.display, makeTp(8.8f, theme.mdCode, mono = true), (cw - 16f).toInt())
                    ensureSpace(sl.height + 3f)
                    bgP.color = theme.mdCodeBg
                    c.drawRect(mx, y, mx + cw, y + sl.height + 3f, bgP)
                    c.save(); c.translate(mx + 8f, y + 1.5f); sl.draw(c); c.restore()
                    y += sl.height + 3f
                }
                "table_row" -> {
                    if (b.cells.isNotEmpty()) {
                        val colW = cw / b.cells.size
                        val rowH = 22f
                        ensureSpace(rowH)
                        if (b.isHeader) {
                            bgP.color = theme.tableHeaderBg
                            c.drawRect(mx, y, mx + cw, y + rowH, bgP)
                        }
                        val st = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = 0.7f; color = theme.border }
                        c.drawRect(mx, y, mx + cw, y + rowH, st)
                        b.cells.forEachIndexed { ci, cell ->
                            val cx = mx + ci * colW
                            if (ci > 0) c.drawLine(cx, y, cx, y + rowH, st)
                            val tp = makeTp(9.5f, if (b.isHeader) theme.mdHeading else theme.text, b.isHeader)
                            c.drawText(cell.text, cx + 6f, y + 14.5f, tp)
                        }
                        y += rowH
                    }
                }
                "image" -> {
                    val imgFile = resolveAsset(vaultRoot, noteFile, b.target)
                    decodeBitmapSampled(imgFile, 1100)?.let { bmp ->
                        val maxW = if (b.widthPx > 0) (b.widthPx * 0.75f).coerceAtMost(cw) else cw
                        val dw = minOf(maxW, cw)
                        val dh = (dw * bmp.height.toFloat() / bmp.width.coerceAtLeast(1)).coerceIn(36f, 320f)
                        ensureSpace(dh + 12f)
                        val dx = when (b.align) {
                            "center" -> mx + (cw - dw) * 0.5f
                            "right" -> mx + (cw - dw)
                            else -> mx
                        }
                        c.drawBitmap(bmp, null, RectF(dx, y + 4f, dx + dw, y + 4f + dh), null)
                        y += dh + 12f
                    }
                }
            }
        }

        val foot = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { color = theme.textMuted; textSize = 8.5f }
        c.drawText("Page $pageNum  •  Slate", pageW - mx - 76f, pageH - 28f, foot)
        pdf.finishPage(page)

        val safeName = title.replace(Regex("[^a-zA-Z0-9._-]+"), "-").trim('-').ifEmpty { "slate-note" }
        val out = File(SlateFileProvider.shareDir(ctx), "$safeName.pdf")
        FileOutputStream(out).use { pdf.writeTo(it) }
        pdf.close()
        return out
    }

    fun exportNotePngCard(
        ctx: Context,
        markdown: String,
        title: String,
        noteFile: File?,
        vaultRoot: File,
        themeName: String,
    ): File {
        val theme = SlateCore.getTheme(themeName)
        val doc = SlateCore.parseRichDoc(markdown)
        val w = 1080
        val pad = 76f
        val cw = w - pad * 2f
        val estH = (220 + doc.blocks.size * 54 + doc.blocks.count { it.kind == "image" } * 340).coerceIn(720, 4096)
        val bmp = Bitmap.createBitmap(w, estH, Bitmap.Config.ARGB_8888)
        val c = Canvas(bmp)
        val bg = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = theme.canvasBg }
        c.drawRect(0f, 0f, w.toFloat(), estH.toFloat(), bg)
        bg.color = theme.sheetBg
        c.drawRoundRect(RectF(36f, 36f, w - 36f, estH - 36f), 28f, 28f, bg)
        var y = 94f
        val tp = TextPaint(Paint.ANTI_ALIAS_FLAG)
        for (b in doc.blocks) {
            if (y > estH - 120f) break
            when (b.kind) {
                "blank" -> y += 16f
                "h1", "h2", "h3", "prose", "bullet", "numbered", "task", "quote" -> {
                    tp.textSize = when (b.kind) { "h1" -> 44f; "h2" -> 30f; "h3" -> 25f; else -> 23f }
                    tp.color = if (b.kind.startsWith("h")) theme.mdHeading else theme.text
                    tp.typeface = Typeface.create(Typeface.DEFAULT, if (b.kind.startsWith("h")) Typeface.BOLD else Typeface.NORMAL)
                    val prefix = when (b.kind) { "bullet" -> "•  "; "numbered" -> "${b.num}.  "; "task" -> if (b.done) "☑  " else "☐  "; else -> "" }
                    val sl = StaticLayout.Builder.obtain(prefix + b.display, 0, (prefix + b.display).length, tp, cw.toInt()).build()
                    c.save(); c.translate(pad, y); sl.draw(c); c.restore()
                    y += sl.height + 14f
                }
                "image" -> {
                    decodeBitmapSampled(resolveAsset(vaultRoot, noteFile, b.target), 960)?.let { ib ->
                        val dw = cw
                        val dh = (dw * ib.height / ib.width.coerceAtLeast(1)).coerceIn(80f, 520f)
                        c.drawBitmap(ib, null, RectF(pad, y, pad + dw, y + dh), null)
                        y += dh + 20f
                    }
                }
            }
        }
        val finalH = (y + 72f).toInt().coerceIn(480, estH)
        val cropped = Bitmap.createBitmap(bmp, 0, 0, w, finalH)
        bmp.recycle()
        val safeName = title.replace(Regex("[^a-zA-Z0-9._-]+"), "-").trim('-').ifEmpty { "slate-note" }
        val out = File(SlateFileProvider.shareDir(ctx), "$safeName.png")
        FileOutputStream(out).use { cropped.compress(Bitmap.CompressFormat.PNG, 95, it) }
        cropped.recycle()
        return out
    }

    fun shareFile(ctx: Context, file: File, mime: String) {
        val uri: Uri = SlateFileProvider.uriFor(ctx, file)
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = mime
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        ctx.startActivity(Intent.createChooser(intent, "Share ${file.name}"))
    }

    fun copyImageToClipboard(ctx: Context, file: File) {
        val dst = File(SlateFileProvider.shareDir(ctx), file.name)
        if (file.canonicalPath != dst.canonicalPath) file.copyTo(dst, overwrite = true)
        val uri = SlateFileProvider.uriFor(ctx, dst)
        val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newUri(ctx.contentResolver, "Slate Image", uri))
    }

    fun bitmapToPngBytes(bmp: Bitmap): ByteArray {
        val out = ByteArrayOutputStream()
        bmp.compress(Bitmap.CompressFormat.PNG, 92, out)
        return out.toByteArray()
    }
}
