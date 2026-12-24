package com.slate.notes

import org.json.JSONArray
import org.json.JSONObject

/**
 * Single JNI gateway into shared pure-Rust `slate-core` (`libslate_jni.so`).
 * All themes, Markdown parsing, templates, search/RRF, and vault file operations
 * come straight from Rust so Windows and Android stay identical and update together.
 */
object SlateCore {
    init {
        System.loadLibrary("slate_jni")
    }

    @JvmStatic external fun nativeCoreVersion(): String
    @JvmStatic external fun nativeThemeJson(name: String): String
    @JvmStatic external fun nativeCommandsJson(): String
    @JvmStatic external fun nativeSlashExpand(id: String, dateIso: String): String
    @JvmStatic external fun nativeParseRichDocJson(markdown: String): String
    @JvmStatic external fun nativeCleanMarkdown(raw: String, stripLeading: Boolean): String
    @JvmStatic external fun nativeFormatMediaEmbed(alt: String, widthPx: Int, align: String, target: String): String
    @JvmStatic external fun nativeParseMediaAttrsJson(altRaw: String): String
    @JvmStatic external fun nativeToggleTaskLine(markdown: String, lineIdx: Int): String
    @JvmStatic external fun nativeToggleInlineWrapJson(text: String, selStart: Int, selEnd: Int, marker: String): String
    @JvmStatic external fun nativeSmartEnter(line: String): String
    @JvmStatic external fun nativeSmartFormat(raw: String): String
    @JvmStatic external fun nativeSetFrontmatterField(raw: String, key: String, value: String): String
    @JvmStatic external fun nativeVaultSeed(vaultRoot: String): String
    @JvmStatic external fun nativeVaultScanJson(vaultRoot: String, view: String, folderRel: String, tagFilter: String, query: String): String
    @JvmStatic external fun nativeVaultCreateNote(vaultRoot: String, folderRel: String, title: String, body: String): String
    @JvmStatic external fun nativeVaultSaveAtomic(absPath: String, content: String): String
    @JvmStatic external fun nativeVaultCreateFolder(vaultRoot: String, parentRel: String, name: String): String
    @JvmStatic external fun nativeVaultRenameFolder(vaultRoot: String, oldRel: String, newName: String): String
    @JvmStatic external fun nativeVaultDeleteFolder(vaultRoot: String, folderRel: String): String
    @JvmStatic external fun nativeVaultMoveNote(vaultRoot: String, absPath: String, folderRel: String): String
    @JvmStatic external fun nativeVaultTrashNote(vaultRoot: String, absPath: String): String
    @JvmStatic external fun nativeVaultRestoreNote(vaultRoot: String, absPath: String): String
    @JvmStatic external fun nativeVaultEmptyTrash(vaultRoot: String): Int
    @JvmStatic external fun nativeVaultToggleTask(absPath: String, lineIdx: Int): String
    @JvmStatic external fun nativeVaultSetMeta(absPath: String, key: String, value: String): String
    @JvmStatic external fun nativeVaultResolveWikilink(vaultRoot: String, target: String): String
    @JvmStatic external fun nativeVaultSaveAssetDedup(vaultRoot: String, ext: String, bytes: ByteArray): String
    @JvmStatic external fun nativeFindAllJson(text: String, query: String, caseSensitive: Boolean, regex: Boolean): String

    fun unwrapResult(json: String): Result<String> {
        val obj = JSONObject(json)
        return if (obj.optBoolean("ok", false)) {
            Result.success(obj.optString("value", ""))
        } else {
            Result.failure(RuntimeException(obj.optString("error", "Unknown core error")))
        }
    }

    fun getTheme(name: String): SlateTheme = SlateTheme.fromJson(nativeThemeJson(name))

    fun getCommands(): Pair<List<SlashOption>, List<PaletteCmd>> {
        val root = JSONObject(nativeCommandsJson())
        val sl = root.optJSONArray("slash") ?: JSONArray()
        val slash = ArrayList<SlashOption>(sl.length())
        for (i in 0 until sl.length()) {
            val o = sl.getJSONObject(i)
            slash.add(SlashOption(o.getString("id"), o.getString("label"), o.optString("hint", "")))
        }
        val pl = root.optJSONArray("palette") ?: JSONArray()
        val pal = ArrayList<PaletteCmd>(pl.length())
        for (i in 0 until pl.length()) {
            val o = pl.getJSONObject(i)
            pal.add(PaletteCmd(o.getString("id"), o.getString("label"), o.optString("shortcut", "")))
        }
        return slash to pal
    }

    fun parseRichDoc(markdown: String): RichDoc {
        val root = JSONObject(nativeParseRichDocJson(markdown))
        val blocksArr = root.optJSONArray("blocks") ?: JSONArray()
        val blocks = ArrayList<RichBlock>(blocksArr.length())
        for (i in 0 until blocksArr.length()) {
            val o = blocksArr.getJSONObject(i)
            val spans = parseSpans(o.optJSONArray("spans"))
            val cellsArr = o.optJSONArray("cells")
            val cells = if (cellsArr != null) {
                List(cellsArr.length()) { ci ->
                    val co = cellsArr.getJSONObject(ci)
                    RichTableCell(co.optString("text", ""), parseSpans(co.optJSONArray("spans")))
                }
            } else {
                emptyList()
            }
            blocks.add(
                RichBlock(
                    lineIdx = o.getInt("line"),
                    kind = o.getString("kind"),
                    display = o.optString("display", ""),
                    spans = spans,
                    indent = o.optInt("indent", 0),
                    num = o.optInt("num", 1),
                    done = o.optBoolean("done", false),
                    callout = o.optInt("callout", 0),
                    lang = o.optString("lang", ""),
                    isHeader = o.optBoolean("header", false),
                    cells = cells,
                    target = o.optString("target", ""),
                    alt = o.optString("alt", ""),
                    widthPx = o.optInt("w", 0),
                    align = o.optString("align", "left"),
                    label = o.optString("label", ""),
                )
            )
        }
        return RichDoc(
            encrypted = root.optBoolean("encrypted", false),
            bodyStartLine = root.optInt("bodyStartLine", 0),
            wordCount = root.optInt("wordCount", 0),
            readingMins = root.optInt("readingMins", 0),
            blocks = blocks,
        )
    }

    private fun parseSpans(arr: JSONArray?): List<RichSpan> {
        if (arr == null || arr.length() == 0) return emptyList()
        val out = ArrayList<RichSpan>(arr.length())
        for (i in 0 until arr.length()) {
            val so = arr.getJSONObject(i)
            out.add(
                RichSpan(
                    start = so.getInt("s"),
                    len = so.getInt("l"),
                    style = so.getString("k"),
                    target = if (so.has("t")) so.optString("t", "") else null,
                )
            )
        }
        return out
    }

    fun scanVault(
        vaultRoot: String,
        view: String,
        folderRel: String = "",
        tagFilter: String = "",
        query: String = "",
    ): VaultSnapshot {
        val root = JSONObject(nativeVaultScanJson(vaultRoot, view, folderRel, tagFilter, query))
        val fArr = root.optJSONArray("folders") ?: JSONArray()
        val folders = List(fArr.length()) { i ->
            val o = fArr.getJSONObject(i)
            VaultFolder(o.getString("rel"), o.getString("name"), o.getInt("depth"), o.getInt("count"))
        }
        val nArr = root.optJSONArray("notes") ?: JSONArray()
        val notes = List(nArr.length()) { i ->
            val o = nArr.getJSONObject(i)
            val tgArr = o.optJSONArray("tags") ?: JSONArray()
            val tags = List(tgArr.length()) { ti -> tgArr.getString(ti) }
            VaultNote(
                relPath = o.getString("rel"),
                absPath = o.getString("abs"),
                folderRel = o.optString("folder", ""),
                title = o.optString("title", "Untitled"),
                excerpt = o.optString("excerpt", ""),
                pinned = o.optBoolean("pinned", false),
                trashed = o.optBoolean("trashed", false),
                encrypted = o.optBoolean("encrypted", false),
                firstImage = if (o.has("firstImage")) o.optString("firstImage", "") else null,
                words = o.optInt("words", 0),
                mins = o.optInt("mins", 0),
                openTasks = o.optInt("openTasks", 0),
                totalTasks = o.optInt("totalTasks", 0),
                mtimeMs = o.optLong("mtime", 0L),
                tags = tags,
            )
        }
        val tArr = root.optJSONArray("tags") ?: JSONArray()
        val tags = List(tArr.length()) { i ->
            val o = tArr.getJSONObject(i)
            o.getString("tag") to o.getInt("count")
        }
        val tkArr = root.optJSONArray("tasks") ?: JSONArray()
        val tasks = List(tkArr.length()) { i ->
            val o = tkArr.getJSONObject(i)
            VaultTask(
                noteRel = o.getString("noteRel"),
                noteAbs = o.getString("noteAbs"),
                noteTitle = o.getString("noteTitle"),
                line = o.getInt("line"),
                done = o.getBoolean("done"),
                text = o.getString("text"),
            )
        }
        return VaultSnapshot(folders, notes, tags, tasks)
    }

    fun parseWrapEdit(text: String, selStart: Int, selEnd: Int, marker: String): WrapEdit {
        val o = JSONObject(nativeToggleInlineWrapJson(text, selStart, selEnd, marker))
        return WrapEdit(o.getString("text"), o.getInt("selStart"), o.getInt("selEnd"))
    }

    fun parseMediaAttrs(altRaw: String): MediaAttrs {
        val o = JSONObject(nativeParseMediaAttrsJson(altRaw))
        return MediaAttrs(o.optString("alt", ""), o.optInt("w", 0), o.optString("align", "left"))
    }

    fun findAll(text: String, query: String, caseSensitive: Boolean, regex: Boolean): List<FindHit> {
        val root = JSONObject(nativeFindAllJson(text, query, caseSensitive, regex))
        if (!root.optBoolean("ok", false)) return emptyList()
        val arr = root.optJSONArray("hits") ?: JSONArray()
        return List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            FindHit(o.getInt("s"), o.getInt("e"))
        }
    }
}

data class SlateTheme(
    val id: String,
    val label: String,
    val isDark: Boolean,
    val chromeBg: Int,
    val chromeBgOpaque: Int,
    val railBg: Int,
    val drawerBg: Int,
    val canvasBg: Int,
    val sheetBg: Int,
    val surfaceBg: Int,
    val surfaceHover: Int,
    val shadow: Int,
    val border: Int,
    val borderSubtle: Int,
    val text: Int,
    val textSecondary: Int,
    val textMuted: Int,
    val accent: Int,
    val accentSoft: Int,
    val selection: Int,
    val findMatch: Int,
    val findActive: Int,
    val caret: Int,
    val overlayBg: Int,
    val overlayBorder: Int,
    val inputBg: Int,
    val warn: Int,
    val danger: Int,
    val success: Int,
    val mdHeading: Int,
    val mdMarker: Int,
    val mdCode: Int,
    val mdCodeBg: Int,
    val mdQuote: Int,
    val mdQuoteBg: Int,
    val mdLink: Int,
    val mdHighlightBg: Int,
    val tableHeaderBg: Int,
    val dotGrid: Int,
) {
    companion object {
        val CYCLE = listOf("paper", "sepia", "graphite", "oled")

        fun fromJson(json: String): SlateTheme {
            val o = JSONObject(json)
            fun c(k: String): Int = o.getLong(k).toInt()
            return SlateTheme(
                id = o.getString("id"),
                label = o.getString("label"),
                isDark = o.getBoolean("isDark"),
                chromeBg = c("chromeBg"),
                chromeBgOpaque = c("chromeBgOpaque"),
                railBg = c("railBg"),
                drawerBg = c("drawerBg"),
                canvasBg = c("canvasBg"),
                sheetBg = c("sheetBg"),
                surfaceBg = c("surfaceBg"),
                surfaceHover = c("surfaceHover"),
                shadow = c("shadow"),
                border = c("border"),
                borderSubtle = c("borderSubtle"),
                text = c("text"),
                textSecondary = c("textSecondary"),
                textMuted = c("textMuted"),
                accent = c("accent"),
                accentSoft = c("accentSoft"),
                selection = c("selection"),
                findMatch = c("findMatch"),
                findActive = c("findActive"),
                caret = c("caret"),
                overlayBg = c("overlayBg"),
                overlayBorder = c("overlayBorder"),
                inputBg = c("inputBg"),
                warn = c("warn"),
                danger = c("danger"),
                success = c("success"),
                mdHeading = c("mdHeading"),
                mdMarker = c("mdMarker"),
                mdCode = c("mdCode"),
                mdCodeBg = c("mdCodeBg"),
                mdQuote = c("mdQuote"),
                mdQuoteBg = c("mdQuoteBg"),
                mdLink = c("mdLink"),
                mdHighlightBg = c("mdHighlightBg"),
                tableHeaderBg = c("tableHeaderBg"),
                dotGrid = c("dotGrid"),
            )
        }
    }
}

data class SlashOption(val id: String, val label: String, val hint: String)
data class PaletteCmd(val id: String, val label: String, val shortcut: String)
data class RichSpan(val start: Int, val len: Int, val style: String, val target: String?)
data class RichTableCell(val text: String, val spans: List<RichSpan>)

data class RichBlock(
    val lineIdx: Int,
    val kind: String,
    val display: String,
    val spans: List<RichSpan>,
    val indent: Int,
    val num: Int,
    val done: Boolean,
    val callout: Int,
    val lang: String,
    val isHeader: Boolean,
    val cells: List<RichTableCell>,
    val target: String,
    val alt: String,
    val widthPx: Int,
    val align: String,
    val label: String,
)

data class RichDoc(
    val encrypted: Boolean,
    val bodyStartLine: Int,
    val wordCount: Int,
    val readingMins: Int,
    val blocks: List<RichBlock>,
)

data class VaultFolder(val relPath: String, val name: String, val depth: Int, val noteCount: Int)

data class VaultNote(
    val relPath: String,
    val absPath: String,
    val folderRel: String,
    val title: String,
    val excerpt: String,
    val pinned: Boolean,
    val trashed: Boolean,
    val encrypted: Boolean,
    val firstImage: String?,
    val words: Int,
    val mins: Int,
    val openTasks: Int,
    val totalTasks: Int,
    val mtimeMs: Long,
    val tags: List<String>,
)

data class VaultTask(
    val noteRel: String,
    val noteAbs: String,
    val noteTitle: String,
    val line: Int,
    val done: Boolean,
    val text: String,
)

data class VaultSnapshot(
    val folders: List<VaultFolder>,
    val notes: List<VaultNote>,
    val tags: List<Pair<String, Int>>,
    val tasks: List<VaultTask>,
)

data class WrapEdit(val text: String, val selStart: Int, val selEnd: Int)
data class MediaAttrs(val alt: String, val widthPx: Int, val align: String)
data class FindHit(val start: Int, val end: Int)
