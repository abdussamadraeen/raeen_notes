package com.slate.notes

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.Dialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : Activity() {

    private val REQ_PICK_IMAGE = 1001
    private val REQ_MIC_PERM = 1002
    private val REQ_PICK_SAVE_IMG = 1003

    private lateinit var prefs: android.content.SharedPreferences
    private lateinit var vaultRoot: File
    private lateinit var theme: SlateTheme
    private lateinit var slashOptions: List<SlashOption>
    private lateinit var paletteCmds: List<PaletteCmd>
    private val voice = VoiceMemoHelper(this)

    private var viewMode = "all" // all, pinned, tasks, locked, trash, folder
    private var activeFolderRel = ""
    private var activeTag = ""
    private var searchQuery = ""
    private var snapshot = VaultSnapshot(emptyList(), emptyList(), emptyList(), emptyList())

    private var activeNoteFile: File? = null
    private var activeNoteContent = ""
    private var activeNoteTitle = "Untitled"
    private var activeNoteTags: List<String> = emptyList()
    private var activeNotePinned = false
    private var activeNoteEncrypted = false
    private var sourceMode = false
    private var drawerOpen = false
    private var pendingSaveImageFile: File? = null

    private val undoStack = ArrayDeque<String>()
    private val redoStack = ArrayDeque<String>()
    private var suppressWatcher = false

    private val dp get() = resources.displayMetrics.density
    private fun d(v: Int) = (v * dp).toInt()
    private fun isWide() = resources.configuration.screenWidthDp >= 720

    // Root views
    private lateinit var rootFrame: FrameLayout
    private lateinit var mainRow: LinearLayout
    private lateinit var foldersPane: LinearLayout
    private lateinit var foldersContainer: LinearLayout
    private lateinit var listPane: LinearLayout
    private lateinit var listHeaderTitle: TextView
    private lateinit var listHeaderSub: TextView
    private lateinit var listSearchInput: EditText
    private lateinit var notesScrollContainer: LinearLayout
    private lateinit var editorPane: LinearLayout
    private lateinit var editorTitleCrumb: TextView
    private lateinit var editorActionBar: LinearLayout
    private lateinit var richScroll: ScrollView
    private lateinit var richView: RichNoteView
    private lateinit var sourceEdit: EditText
    private lateinit var tasksContainer: LinearLayout
    private lateinit var tasksScroll: ScrollView
    private lateinit var drawerBackdrop: View
    private lateinit var drawerHost: FrameLayout
    private var mobileStage = 0 // 0=list, 1=editor (phones only)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = getSharedPreferences("slate_prefs", Context.MODE_PRIVATE)
        val themeName = prefs.getString("theme", "paper") ?: "paper"
        theme = SlateCore.getTheme(themeName)
        val cmds = SlateCore.getCommands()
        slashOptions = cmds.first
        paletteCmds = cmds.second

        vaultRoot = resolveVaultRoot()
        SlateCore.nativeVaultSeed(vaultRoot.absolutePath)

        buildUi()
        applyThemeChrome()
        refreshVault()
        handleIncomingIntent(intent)

        if (activeNoteFile == null && snapshot.notes.isNotEmpty()) {
            val first = snapshot.notes.first()
            openNote(File(first.absPath), switchToEditor = isWide())
        }
        updatePaneVisibility()
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        if (intent != null) handleIncomingIntent(intent)
    }

    override fun onDestroy() {
        super.onDestroy()
        saveActiveNoteIfNeeded()
        voice.stopPlay()
        voice.stopRecording()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        when {
            drawerOpen -> { drawerOpen = false; updatePaneVisibility() }
            !isWide() && mobileStage == 1 -> {
                saveActiveNoteIfNeeded()
                mobileStage = 0
                refreshVault()
                updatePaneVisibility()
            }
            else -> super.onBackPressed()
        }
    }

    private fun resolveVaultRoot(): File {
        val custom = prefs.getString("vault_root", null)
        if (!custom.isNullOrBlank()) {
            val f = File(custom)
            if (f.exists() || f.mkdirs()) return f
        }
        // User-accessible app documents folder (`Android/data/com.slate.notes/files/SlateVault`)
        // easily synced with Windows Slate via Syncthing/USB/Files.
        val base = getExternalFilesDir(null) ?: filesDir
        return File(base, "SlateVault").apply { mkdirs() }
    }

    private fun handleIncomingIntent(it: Intent) {
        if (it.action != Intent.ACTION_SEND) return
        when {
            it.type?.startsWith("text/") == true -> {
                val txt = it.getStringExtra(Intent.EXTRA_TEXT)?.trim() ?: return
                if (txt.isEmpty()) return
                val title = txt.lineSequence().first().take(40).ifEmpty { "Shared Note" }
                val res = SlateCore.unwrapResult(SlateCore.nativeVaultCreateNote(vaultRoot.absolutePath, "", title, "# $title\n\n$txt\n"))
                res.onSuccess { p ->
                    refreshVault()
                    openNote(File(p), switchToEditor = true)
                    toast("Note created from share")
                }
            }
            it.type?.startsWith("image/") == true -> {
                @Suppress("DEPRECATION")
                val uri = it.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: return
                importImageUri(uri)
            }
        }
    }

    private fun buildUi() {
        rootFrame = FrameLayout(this)
        mainRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }

        // ---- PANE 1: Folders & Navigation ----
        foldersPane = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val fpScroll = ScrollView(this)
        foldersContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(d(10), d(12), d(10), d(16))
        }
        fpScroll.addView(foldersContainer)
        foldersPane.addView(fpScroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // ---- PANE 2: Note List & Search ----
        listPane = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val listHeader = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(d(12), d(12), d(12), d(6))
        }
        val drawerBtn = iconButton(SlateIcons.Kind.SIDEBAR, 36) {
            drawerOpen = !drawerOpen
            updatePaneVisibility()
        }
        listHeader.addView(drawerBtn)

        val titleCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(d(6), 0, d(6), 0)
        }
        listHeaderTitle = TextView(this).apply {
            textSize = 19f
            paint.isFakeBoldText = true
        }
        listHeaderSub = TextView(this).apply { textSize = 11.5f }
        titleCol.addView(listHeaderTitle)
        titleCol.addView(listHeaderSub)
        listHeader.addView(titleCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))

        listHeader.addView(iconButton(SlateIcons.Kind.SEARCH, 34) { showCommandPalette() })
        val addBtn = iconButton(SlateIcons.Kind.PLUS, 34, filledAccent = true) { createNewNote() }
        listHeader.addView(addBtn, LinearLayout.LayoutParams(d(34), d(34)).apply { marginStart = d(6) })
        listPane.addView(listHeader)

        val searchWrap = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(d(10), 0, d(10), d(8))
        }
        listSearchInput = EditText(this).apply {
            hint = "Search notes & #tags…"
            textSize = 13.5f
            isSingleLine = true
            setPadding(d(12), d(8), d(12), d(8))
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    searchQuery = s?.toString().orEmpty()
                    refreshVault()
                }
            })
        }
        searchWrap.addView(listSearchInput, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        listPane.addView(searchWrap)

        val notesScroll = ScrollView(this)
        notesScrollContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(d(10), d(4), d(10), d(20))
        }
        notesScroll.addView(notesScrollContainer)
        listPane.addView(notesScroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // ---- PANE 3: Editor / Writing Sheet / Tasks ----
        editorPane = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // Top Titlebar
        val edTop = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(d(10), d(8), d(10), d(8))
        }
        edTop.addView(iconButton(SlateIcons.Kind.CHEVRON_LEFT, 36) {
            if (isWide()) {
                drawerOpen = !drawerOpen
                updatePaneVisibility()
            } else {
                saveActiveNoteIfNeeded()
                mobileStage = 0
                refreshVault()
                updatePaneVisibility()
            }
        })
        editorTitleCrumb = TextView(this).apply {
            textSize = 15f
            paint.isFakeBoldText = true
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            setPadding(d(6), 0, d(6), 0)
        }
        edTop.addView(editorTitleCrumb, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        edTop.addView(iconButton(SlateIcons.Kind.SEARCH, 34) { showFindReplaceDialog() })
        edTop.addView(iconButton(SlateIcons.Kind.SHARE, 34) { showShareMenu() })
        edTop.addView(iconButton(if (theme.isDark) SlateIcons.Kind.SUN else SlateIcons.Kind.MOON, 34) {
            cycleTheme()
        })
        editorPane.addView(edTop)

        // Formatting & Action Toolbar
        val tbScroll = HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false }
        editorActionBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(d(8), d(4), d(8), d(6))
        }
        tbScroll.addView(editorActionBar)
        editorPane.addView(tbScroll)

        // Rich Sheet Canvas
        richView = RichNoteView(this, object : RichNoteView.Callbacks {
            override fun onToggleTask(lineIdx: Int) {
                if (activeNoteFile == null) return
                activeNoteContent = SlateCore.nativeToggleTaskLine(activeNoteContent, lineIdx)
                saveActiveNoteIfNeeded()
                renderActiveNote()
                refreshVault()
            }

            override fun onEditNote(lineIdx: Int) {
                if (activeNoteEncrypted) { showUnlockDialog(); return }
                switchToSource(true, lineIdx)
            }

            override fun onOpenLink(target: String) {
                if (target.startsWith("wiki:")) {
                    openOrCreateWikilink(target.removePrefix("wiki:"))
                } else if (target.startsWith("http://") || target.startsWith("https://")) {
                    runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(target))) }
                }
            }

            override fun onCopyCode(openLineIdx: Int) {
                val lines = activeNoteContent.split('\n')
                val sb = StringBuilder()
                for (i in (openLineIdx + 1) until lines.size) {
                    val tr = lines[i].trim()
                    if (tr.startsWith("```") || tr.startsWith("~~~")) break
                    if (sb.isNotEmpty()) sb.append('\n')
                    sb.append(lines[i])
                }
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("Code", sb.toString()))
                toast("Code copied")
            }

            override fun onImageResizeCommit(lineIdx: Int, newWidthPx: Int) {
                commitImageAttrs(lineIdx, newWidthPx, null)
            }

            override fun onImageAction(lineIdx: Int, action: String) {
                handleImageAction(lineIdx, action)
            }

            override fun onImageLongPress(lineIdx: Int) {
                showImageMenu(lineIdx)
            }

            override fun onOpenSketch(file: File) {
                SketchDialog(this@MainActivity, theme, vaultRoot, file) { _, _ ->
                    renderActiveNote()
                }.show()
            }

            override fun onToggleAudio(file: File) {
                val nowPlaying = voice.togglePlay(file) { runOnUiThread { richView.setPlayingAudio(null) } }
                richView.setPlayingAudio(if (nowPlaying) file.absolutePath else null)
            }

            override fun onOpenLightbox(file: File) {
                showLightbox(file)
            }

            override fun onLongPressEditor() {
                showEditorMenu()
            }
        })
        richScroll = ScrollView(this).apply {
            isFillViewport = true
            addView(richView, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        editorPane.addView(richScroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // Source / Markdown Editor
        sourceEdit = EditText(this).apply {
            visibility = View.GONE
            gravity = Gravity.TOP or Gravity.START
            typeface = Typeface.MONOSPACE
            textSize = 14.5f
            setBackgroundColor(Color.TRANSPARENT)
            setPadding(d(20), d(16), d(20), d(120))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {
                    if (!suppressWatcher && c == 1 && s != null && a < s.length) {
                        val ch = s[a]
                        if (ch == '\n') handleSmartEnter(a)
                        else if (ch == '/' && (a == 0 || s[a - 1] == '\n')) showSlashMenu(a)
                    }
                }
                override fun afterTextChanged(s: Editable?) {
                    if (suppressWatcher) return
                    val next = s?.toString().orEmpty()
                    if (next != activeNoteContent) {
                        if (undoStack.size > 80) undoStack.removeFirst()
                        undoStack.addLast(activeNoteContent)
                        redoStack.clear()
                        activeNoteContent = next
                        saveActiveNoteIfNeeded()
                    }
                }
            })
        }
        editorPane.addView(sourceEdit, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // Tasks Workspace View
        tasksScroll = ScrollView(this).apply { visibility = View.GONE }
        tasksContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(d(18), d(14), d(18), d(32))
        }
        tasksScroll.addView(tasksContainer)
        editorPane.addView(tasksScroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // Assemble panes
        mainRow.addView(foldersPane, LinearLayout.LayoutParams(d(196), ViewGroup.LayoutParams.MATCH_PARENT))
        mainRow.addView(listPane, LinearLayout.LayoutParams(d(260), ViewGroup.LayoutParams.MATCH_PARENT))
        mainRow.addView(editorPane, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f))
        rootFrame.addView(mainRow, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        // Mobile drawer overlay
        drawerBackdrop = View(this).apply {
            setBackgroundColor(0x66000000)
            visibility = View.GONE
            setOnClickListener { drawerOpen = false; updatePaneVisibility() }
        }
        drawerHost = FrameLayout(this).apply { visibility = View.GONE }
        rootFrame.addView(drawerBackdrop, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        rootFrame.addView(drawerHost, FrameLayout.LayoutParams(d(256), ViewGroup.LayoutParams.MATCH_PARENT))

        setContentView(rootFrame)
        rebuildActionBar()
    }

    private fun updatePaneVisibility() {
        val wide = isWide()
        if (wide) {
            // 3-pane tablet/landscape layout matching Windows Slate
            drawerBackdrop.visibility = View.GONE
            drawerHost.visibility = View.GONE
            if (foldersPane.parent !== mainRow) {
                (foldersPane.parent as? ViewGroup)?.removeView(foldersPane)
                mainRow.addView(foldersPane, 0, LinearLayout.LayoutParams(d(196), ViewGroup.LayoutParams.MATCH_PARENT))
            }
            foldersPane.visibility = View.VISIBLE
            listPane.visibility = View.VISIBLE
            editorPane.visibility = View.VISIBLE
            listPane.layoutParams = LinearLayout.LayoutParams(d(260), ViewGroup.LayoutParams.MATCH_PARENT)
            editorPane.layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f)
        } else {
            // Phone layout: slide-over drawer + full-screen List OR Editor
            listPane.visibility = if (mobileStage == 0) View.VISIBLE else View.GONE
            editorPane.visibility = if (mobileStage == 1) View.VISIBLE else View.GONE
            if (mobileStage == 0) listPane.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
            if (mobileStage == 1) editorPane.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)

            if (drawerOpen) {
                if (foldersPane.parent !== drawerHost) {
                    (foldersPane.parent as? ViewGroup)?.removeView(foldersPane)
                    drawerHost.addView(foldersPane, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                }
                foldersPane.visibility = View.VISIBLE
                drawerBackdrop.visibility = View.VISIBLE
                drawerHost.visibility = View.VISIBLE
            } else {
                drawerBackdrop.visibility = View.GONE
                drawerHost.visibility = View.GONE
            }
        }
    }

    private fun applyThemeChrome() {
        window.statusBarColor = theme.chromeBgOpaque
        window.navigationBarColor = theme.canvasBg
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            var flags = window.decorView.systemUiVisibility
            flags = if (theme.isDark) flags and View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR.inv()
            else flags or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
            window.decorView.systemUiVisibility = flags
        }
        rootFrame.setBackgroundColor(theme.canvasBg)
        foldersPane.setBackgroundColor(theme.railBg)
        listPane.setBackgroundColor(theme.drawerBg)
        editorPane.setBackgroundColor(theme.canvasBg)
        listHeaderTitle.setTextColor(theme.text)
        listHeaderSub.setTextColor(theme.textMuted)
        listSearchInput.setTextColor(theme.text)
        listSearchInput.setHintTextColor(theme.textMuted)
        listSearchInput.background = GradientDrawable().apply {
            cornerRadius = 10f * dp
            setColor(theme.inputBg)
            setStroke((1f * dp).toInt(), theme.borderSubtle)
        }
        editorTitleCrumb.setTextColor(theme.text)
        sourceEdit.setTextColor(theme.text)
        richScroll.setBackgroundColor(theme.canvasBg)
        tasksScroll.setBackgroundColor(theme.canvasBg)
        rebuildActionBar()
        renderFolders()
        renderNoteList()
        renderActiveNote()
        renderTasksView()
    }

    private fun cycleTheme() {
        val idx = SlateTheme.CYCLE.indexOf(theme.id)
        val next = SlateTheme.CYCLE[(idx + 1) % SlateTheme.CYCLE.size]
        theme = SlateCore.getTheme(next)
        prefs.edit().putString("theme", next).apply()
        applyThemeChrome()
        toast(theme.label)
    }

    private fun rebuildActionBar() {
        editorActionBar.removeAllViews()
        fun addTextBtn(lbl: String, onClick: () -> Unit) {
            val tv = TextView(this).apply {
                text = lbl
                textSize = 12.5f
                paint.isFakeBoldText = true
                setTextColor(theme.textSecondary)
                setPadding(d(10), d(6), d(10), d(6))
                background = GradientDrawable().apply {
                    cornerRadius = 7f * dp
                    setColor(theme.surfaceBg)
                    setStroke((1f * dp).toInt(), theme.borderSubtle)
                }
                setOnClickListener { onClick() }
            }
            editorActionBar.addView(tv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = d(5) })
        }
        fun addIconBtn(kind: SlateIcons.Kind, active: Boolean = false, onClick: () -> Unit) {
            val iv = ImageView(this).apply {
                setImageDrawable(SlateIcons.drawable(kind, d(18), if (active) theme.accent else theme.textSecondary))
                scaleType = ImageView.ScaleType.CENTER
                background = GradientDrawable().apply {
                    cornerRadius = 7f * dp
                    setColor(if (active) theme.accentSoft else theme.surfaceBg)
                    setStroke((1f * dp).toInt(), if (active) theme.accent else theme.borderSubtle)
                }
                setOnClickListener { onClick() }
            }
            editorActionBar.addView(iv, LinearLayout.LayoutParams(d(34), d(32)).apply { marginEnd = d(5) })
        }

        addTextBtn(if (sourceMode) "Clean" else "Source") { switchToSource(!sourceMode, 0) }
        addTextBtn("/") { showSlashMenu(sourceEdit.selectionStart.coerceAtLeast(0)) }
        addTextBtn("H1") { toggleLinePrefix("# ") }
        addTextBtn("H2") { toggleLinePrefix("## ") }
        addIconBtn(SlateIcons.Kind.BOLD) { applyInlineWrap("**") }
        addIconBtn(SlateIcons.Kind.ITALIC) { applyInlineWrap("*") }
        addTextBtn("Hi") { applyInlineWrap("==") }
        addIconBtn(SlateIcons.Kind.BULLET) { toggleLinePrefix("- ") }
        addIconBtn(SlateIcons.Kind.NUMBERED) { toggleLinePrefix("1. ") }
        addIconBtn(SlateIcons.Kind.TASKS) { toggleLinePrefix("- [ ] ") }
        addIconBtn(SlateIcons.Kind.QUOTE) { toggleLinePrefix("> ") }
        addIconBtn(SlateIcons.Kind.TABLE) { insertAtCursor(SlateCore.nativeSlashExpand("table", todayIso())) }
        addIconBtn(SlateIcons.Kind.DIVIDER) { insertAtCursor("\n---\n") }
        addIconBtn(SlateIcons.Kind.IMAGE) { pickImage() }
        addTextBtn("Paste") { pasteClipboardImageOrText() }
        addIconBtn(SlateIcons.Kind.SKETCH) {
            SketchDialog(this, theme, vaultRoot, null) { _, rel ->
                insertAtCursor("\n![Sketch]($rel)\n")
            }.show()
        }
        addIconBtn(SlateIcons.Kind.MIC, voice.recordingFile != null) { toggleVoiceRecording() }
        addIconBtn(if (activeNotePinned) SlateIcons.Kind.PIN_FILLED else SlateIcons.Kind.PIN, activeNotePinned) { togglePinActive() }
        addIconBtn(if (activeNoteEncrypted) SlateIcons.Kind.UNLOCK else SlateIcons.Kind.LOCK, activeNoteEncrypted) {
            if (activeNoteEncrypted) showUnlockDialog() else showLockDialog()
        }
        addIconBtn(SlateIcons.Kind.UNDO) { performUndo() }
        addIconBtn(SlateIcons.Kind.MOVE_FOLDER) { showMoveFolderDialog() }
    }

    private fun refreshVault() {
        snapshot = SlateCore.scanVault(vaultRoot.absolutePath, viewMode, activeFolderRel, activeTag, searchQuery)
        renderFolders()
        renderNoteList()
        renderTasksView()
    }

    private fun renderFolders() {
        foldersContainer.removeAllViews()
        fun navRow(label: String, icon: SlateIcons.Kind, selected: Boolean, count: Int = -1, onLong: (() -> Unit)? = null, onClick: () -> Unit) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(d(10), d(9), d(10), d(9))
                background = GradientDrawable().apply {
                    cornerRadius = 8f * dp
                    setColor(if (selected) theme.accentSoft else Color.TRANSPARENT)
                }
                setOnClickListener { onClick() }
                if (onLong != null) setOnLongClickListener { onLong(); true }
            }
            val iv = ImageView(this).apply {
                setImageDrawable(SlateIcons.drawable(icon, d(16), if (selected) theme.accent else theme.textSecondary))
            }
            row.addView(iv, LinearLayout.LayoutParams(d(18), d(18)).apply { marginEnd = d(10) })
            val tv = TextView(this).apply {
                text = label
                textSize = 13.5f
                paint.isFakeBoldText = selected
                setTextColor(if (selected) theme.accent else theme.text)
            }
            row.addView(tv, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            if (count >= 0) {
                row.addView(TextView(this).apply {
                    text = count.toString()
                    textSize = 11.5f
                    setTextColor(theme.textMuted)
                })
            }
            foldersContainer.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = d(2) })
        }

        val brand = TextView(this).apply {
            text = "Slate"
            textSize = 20f
            paint.isFakeBoldText = true
            setTextColor(theme.text)
            setPadding(d(10), d(2), d(10), d(12))
        }
        foldersContainer.addView(brand)

        navRow("All Notes", SlateIcons.Kind.NOTES, viewMode == "all" && activeTag.isEmpty()) {
            viewMode = "all"; activeFolderRel = ""; activeTag = ""; drawerOpen = false; updatePaneVisibility(); refreshVault(); showTasks(false)
        }
        navRow("Pinned", SlateIcons.Kind.PIN, viewMode == "pinned") {
            viewMode = "pinned"; activeFolderRel = ""; activeTag = ""; drawerOpen = false; updatePaneVisibility(); refreshVault(); showTasks(false)
        }
        val openTasks = snapshot.tasks.count { !it.done }
        navRow("Tasks", SlateIcons.Kind.TASKS, viewMode == "tasks", openTasks) {
            viewMode = "tasks"; activeFolderRel = ""; activeTag = ""; drawerOpen = false; mobileStage = 1; updatePaneVisibility(); refreshVault(); showTasks(true)
        }
        navRow("Locked", SlateIcons.Kind.LOCK, viewMode == "locked") {
            viewMode = "locked"; activeFolderRel = ""; activeTag = ""; drawerOpen = false; updatePaneVisibility(); refreshVault(); showTasks(false)
        }

        val fHead = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(d(10), d(16), d(4), d(4))
        }
        fHead.addView(TextView(this).apply {
            text = "FOLDERS"
            textSize = 10.5f
            paint.isFakeBoldText = true
            setTextColor(theme.textMuted)
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        fHead.addView(iconButton(SlateIcons.Kind.FOLDER_PLUS, 28) { showNewFolderDialog("") })
        foldersContainer.addView(fHead)

        for (f in snapshot.folders) {
            val pad = d(10 + f.depth.coerceAtMost(3) * 12)
            val selected = viewMode == "folder" && activeFolderRel == f.relPath
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(pad, d(8), d(10), d(8))
                background = GradientDrawable().apply {
                    cornerRadius = 8f * dp
                    setColor(if (selected) theme.accentSoft else Color.TRANSPARENT)
                }
                setOnClickListener {
                    viewMode = "folder"; activeFolderRel = f.relPath; activeTag = ""
                    drawerOpen = false; updatePaneVisibility(); refreshVault(); showTasks(false)
                }
                setOnLongClickListener { showFolderMenu(f); true }
            }
            row.addView(ImageView(this).apply {
                setImageDrawable(SlateIcons.drawable(SlateIcons.Kind.FOLDER, d(15), if (selected) theme.accent else theme.textSecondary))
            }, LinearLayout.LayoutParams(d(17), d(17)).apply { marginEnd = d(9) })
            row.addView(TextView(this).apply {
                text = f.name; textSize = 13.5f; setTextColor(if (selected) theme.accent else theme.text)
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            if (f.noteCount > 0) {
                row.addView(TextView(this).apply {
                    text = f.noteCount.toString(); textSize = 11.5f; setTextColor(theme.textMuted)
                })
            }
            foldersContainer.addView(row)
        }

        if (snapshot.tags.isNotEmpty()) {
            foldersContainer.addView(TextView(this).apply {
                text = "TAGS"; textSize = 10.5f; paint.isFakeBoldText = true; setTextColor(theme.textMuted)
                setPadding(d(10), d(16), d(10), d(4))
            })
            for ((tag, cnt) in snapshot.tags.take(12)) {
                navRow("#$tag", SlateIcons.Kind.TAG, activeTag == tag, cnt) {
                    activeTag = if (activeTag == tag) "" else tag
                    viewMode = "all"; drawerOpen = false; updatePaneVisibility(); refreshVault(); showTasks(false)
                }
            }
        }

        val div = View(this).apply { setBackgroundColor(theme.borderSubtle) }
        foldersContainer.addView(div, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, d(1)).apply { topMargin = d(14); bottomMargin = d(6) })
        navRow("Trash", SlateIcons.Kind.TRASH, viewMode == "trash") {
            viewMode = "trash"; activeFolderRel = ""; activeTag = ""; drawerOpen = false; updatePaneVisibility(); refreshVault(); showTasks(false)
        }
        if (viewMode == "trash" && snapshot.notes.isNotEmpty()) {
            val emptyBtn = TextView(this).apply {
                text = "Empty Trash"; textSize = 12.5f; paint.isFakeBoldText = true; setTextColor(theme.danger)
                setPadding(d(14), d(8), d(14), d(8))
                setOnClickListener {
                    val n = SlateCore.nativeVaultEmptyTrash(vaultRoot.absolutePath)
                    refreshVault(); toast("Emptied $n notes")
                }
            }
            foldersContainer.addView(emptyBtn)
        }
    }

    private fun renderNoteList() {
        listHeaderTitle.text = when (viewMode) {
            "pinned" -> "Pinned"
            "trash" -> "Trash"
            "locked" -> "Locked"
            "tasks" -> "Tasks"
            "folder" -> activeFolderRel.substringAfterLast('/')
            else -> if (activeTag.isNotEmpty()) "#$activeTag" else "All Notes"
        }
        listHeaderSub.text = "${snapshot.notes.size} notes"
        notesScrollContainer.removeAllViews()

        if (snapshot.notes.isEmpty()) {
            notesScrollContainer.addView(TextView(this).apply {
                text = "No notes here yet.\nTap + to create one."
                textSize = 13.5f
                gravity = Gravity.CENTER
                setTextColor(theme.textMuted)
                setPadding(d(20), d(60), d(20), d(20))
            })
            return
        }

        var printedPinned = false
        var printedRest = false
        for (n in snapshot.notes) {
            if (viewMode != "trash") {
                if (n.pinned && !printedPinned) {
                    printedPinned = true
                    notesScrollContainer.addView(sectionLabel("PINNED"))
                } else if (!n.pinned && !printedRest) {
                    printedRest = true
                    notesScrollContainer.addView(sectionLabel("NOTES"))
                }
            }
            val selected = activeNoteFile?.absolutePath == n.absPath
            val card = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(d(12), d(11), d(12), d(11))
                background = GradientDrawable().apply {
                    cornerRadius = 11f * dp
                    setColor(if (selected) theme.accentSoft else theme.surfaceBg)
                    setStroke((if (selected) 1.5f else 1f).let { (it * dp).toInt() }, if (selected) theme.accent else theme.borderSubtle)
                }
                setOnClickListener { openNote(File(n.absPath), switchToEditor = true) }
                setOnLongClickListener { showNoteCardMenu(n); true }
            }

            if (selected) {
                val bar = View(this).apply {
                    background = GradientDrawable().apply { cornerRadius = 2f * dp; setColor(theme.accent) }
                }
                card.addView(bar, LinearLayout.LayoutParams(d(3), d(38)).apply { marginEnd = d(9) })
            }

            val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            col.addView(TextView(this).apply {
                text = (if (n.pinned) "📌 " else "") + n.title
                textSize = 14.2f
                paint.isFakeBoldText = true
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                setTextColor(theme.text)
            })
            col.addView(TextView(this).apply {
                text = n.excerpt.ifEmpty { "${n.words} words" }
                textSize = 12f
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                setTextColor(theme.textMuted)
                setPadding(0, d(3), 0, 0)
            })
            card.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))

            if (!n.firstImage.isNullOrEmpty()) {
                val bmp = ExportHelper.decodeBitmapSampled(File(n.firstImage), 160)
                if (bmp != null) {
                    val thumb = ImageView(this).apply {
                        setImageBitmap(bmp)
                        scaleType = ImageView.ScaleType.CENTER_CROP
                        clipToOutline = true
                        background = GradientDrawable().apply { cornerRadius = 8f * dp; setColor(theme.inputBg) }
                    }
                    card.addView(thumb, LinearLayout.LayoutParams(d(46), d(46)).apply { marginStart = d(8) })
                }
            }
            notesScrollContainer.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = d(7) })
        }
    }

    private fun renderTasksView() {
        tasksContainer.removeAllViews()
        tasksContainer.addView(TextView(this).apply {
            text = "Tasks"
            textSize = 24f; paint.isFakeBoldText = true; setTextColor(theme.text)
            setPadding(0, 0, 0, d(10))
        })
        val addRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        val inp = EditText(this).apply {
            hint = "Add a quick task…"
            textSize = 14f; isSingleLine = true; setTextColor(theme.text); setHintTextColor(theme.textMuted)
            setPadding(d(12), d(10), d(12), d(10))
            background = GradientDrawable().apply { cornerRadius = 10f * dp; setColor(theme.surfaceBg); setStroke((1f * dp).toInt(), theme.border) }
        }
        val addTaskBtn = TextView(this).apply {
            text = "Add"; textSize = 13.5f; paint.isFakeBoldText = true; setTextColor(Color.WHITE)
            setPadding(d(14), d(10), d(14), d(10))
            background = GradientDrawable().apply { cornerRadius = 10f * dp; setColor(theme.accent) }
            setOnClickListener {
                val txt = inp.text.toString().trim()
                if (txt.isEmpty()) return@setOnClickListener
                val p = File(vaultRoot, "Tasks Inbox.md")
                val next = (if (p.exists()) p.readText(Charsets.UTF_8) else "# Tasks Inbox\n\n") + "- [ ] $txt\n"
                SlateCore.nativeVaultSaveAtomic(p.absolutePath, next)
                inp.setText(""); refreshVault()
            }
        }
        addRow.addView(inp, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = d(8) })
        addRow.addView(addTaskBtn)
        tasksContainer.addView(addRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = d(14) })

        for (t in snapshot.tasks) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL
                setPadding(d(12), d(11), d(12), d(11))
                background = GradientDrawable().apply { cornerRadius = 10f * dp; setColor(theme.surfaceBg); setStroke((1f * dp).toInt(), theme.borderSubtle) }
                setOnClickListener {
                    SlateCore.nativeVaultToggleTask(t.noteAbs, t.line)
                    if (activeNoteFile?.absolutePath == t.noteAbs) {
                        activeNoteContent = File(t.noteAbs).readText(Charsets.UTF_8)
                        renderActiveNote()
                    }
                    refreshVault()
                }
            }
            val iv = ImageView(this).apply {
                setImageDrawable(SlateIcons.drawable(if (t.done) SlateIcons.Kind.TASKS else SlateIcons.Kind.DIVIDER, d(18), if (t.done) theme.success else theme.textMuted))
            }
            row.addView(iv, LinearLayout.LayoutParams(d(22), d(22)).apply { marginEnd = d(10) })
            val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            col.addView(TextView(this).apply {
                text = t.text; textSize = 14f; setTextColor(if (t.done) theme.textMuted else theme.text)
                if (t.done) paintFlags = paintFlags or android.graphics.Paint.STRIKE_THRU_TEXT_FLAG
            })
            col.addView(TextView(this).apply {
                text = t.noteTitle; textSize = 11.5f; setTextColor(theme.textMuted)
            })
            row.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            tasksContainer.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = d(7) })
        }
    }

    private fun showTasks(show: Boolean) {
        if (show) {
            richScroll.visibility = View.GONE
            sourceEdit.visibility = View.GONE
            tasksScroll.visibility = View.VISIBLE
            editorTitleCrumb.text = "Tasks"
        } else {
            tasksScroll.visibility = View.GONE
            richScroll.visibility = if (sourceMode) View.GONE else View.VISIBLE
            sourceEdit.visibility = if (sourceMode) View.VISIBLE else View.GONE
        }
    }

    private fun openNote(file: File, switchToEditor: Boolean) {
        saveActiveNoteIfNeeded()
        if (!file.exists()) return
        activeNoteFile = file
        activeNoteContent = file.readText(Charsets.UTF_8)
        val matched = snapshot.notes.find { it.absPath == file.absolutePath }
        activeNoteTitle = matched?.title ?: file.nameWithoutExtension
        activeNoteTags = matched?.tags ?: emptyList()
        activeNotePinned = matched?.pinned ?: false
        activeNoteEncrypted = activeNoteContent.contains("SLATE-ENC-V1:")
        undoStack.clear(); redoStack.clear()
        sourceMode = false
        showTasks(false)
        renderActiveNote()
        renderNoteList()
        rebuildActionBar()
        if (switchToEditor) {
            mobileStage = 1
            updatePaneVisibility()
        }
    }

    private fun renderActiveNote() {
        val file = activeNoteFile
        val folderLbl = file?.parentFile?.let { p ->
            if (p.canonicalPath == vaultRoot.canonicalPath) "All Notes" else p.name
        } ?: "All Notes"
        editorTitleCrumb.text = "$folderLbl  ›  ${file?.nameWithoutExtension ?: activeNoteTitle}"
        val doc = SlateCore.parseRichDoc(activeNoteContent)
        activeNoteEncrypted = doc.encrypted
        richView.setState(theme, doc, vaultRoot, file, folderLbl, activeNoteTags, voice.playingPath)
        suppressWatcher = true
        sourceEdit.setText(activeNoteContent)
        suppressWatcher = false
    }

    private fun saveActiveNoteIfNeeded() {
        val f = activeNoteFile ?: return
        if (f.exists() && f.readText(Charsets.UTF_8) == activeNoteContent) return
        SlateCore.nativeVaultSaveAtomic(f.absolutePath, activeNoteContent)
    }

    private fun switchToSource(toSource: Boolean, focusLine: Int) {
        sourceMode = toSource
        tasksScroll.visibility = View.GONE
        richScroll.visibility = if (toSource) View.GONE else View.VISIBLE
        sourceEdit.visibility = if (toSource) View.VISIBLE else View.GONE
        if (toSource) {
            suppressWatcher = true
            sourceEdit.setText(activeNoteContent)
            suppressWatcher = false
            val lines = activeNoteContent.split('\n')
            var pos = 0
            for (i in 0 until focusLine.coerceIn(0, lines.size)) pos += lines[i].length + 1
            sourceEdit.setSelection(pos.coerceIn(0, sourceEdit.text.length))
            sourceEdit.requestFocus()
        } else {
            activeNoteContent = sourceEdit.text.toString()
            saveActiveNoteIfNeeded()
            renderActiveNote()
            refreshVault()
        }
        rebuildActionBar()
    }

    private fun createNewNote(folderOverride: String? = null) {
        val fRel = folderOverride ?: if (viewMode == "folder") activeFolderRel else ""
        val stamp = SimpleDateFormat("MMM d", Locale.US).format(Date())
        SlateCore.unwrapResult(
            SlateCore.nativeVaultCreateNote(vaultRoot.absolutePath, fRel, "Note $stamp", "# Untitled\n\n")
        ).onSuccess { p ->
            refreshVault()
            openNote(File(p), switchToEditor = true)
            switchToSource(true, 0)
        }
    }

    private fun toggleLinePrefix(prefix: String) {
        if (!sourceMode) switchToSource(true, 0)
        val txt = sourceEdit.text.toString()
        val cur = sourceEdit.selectionStart.coerceIn(0, txt.length)
        val ls = txt.lastIndexOf('\n', (cur - 1).coerceAtLeast(0)).let { if (it < 0) 0 else it + 1 }
        val le = txt.indexOf('\n', cur).let { if (it < 0) txt.length else it }
        val line = txt.substring(ls, le)
        val updatedLine = if (line.startsWith(prefix)) line.removePrefix(prefix) else prefix + line
        sourceEdit.text.replace(ls, le, updatedLine)
    }

    private fun applyInlineWrap(marker: String) {
        if (!sourceMode) switchToSource(true, 0)
        val txt = sourceEdit.text.toString()
        val res = SlateCore.parseWrapEdit(txt, sourceEdit.selectionStart, sourceEdit.selectionEnd, marker)
        suppressWatcher = true
        sourceEdit.setText(res.text)
        sourceEdit.setSelection(res.selStart.coerceIn(0, res.text.length), res.selEnd.coerceIn(0, res.text.length))
        suppressWatcher = false
        activeNoteContent = res.text
        saveActiveNoteIfNeeded()
    }

    private fun insertAtCursor(snippet: String) {
        if (sourceMode) {
            val pos = sourceEdit.selectionStart.coerceIn(0, sourceEdit.text.length)
            sourceEdit.text.insert(pos, snippet)
        } else {
            activeNoteContent = activeNoteContent.trimEnd() + "\n" + snippet
            saveActiveNoteIfNeeded()
            renderActiveNote()
            refreshVault()
        }
    }

    private fun handleSmartEnter(nlIdx: Int) {
        val full = sourceEdit.text.toString()
        val ls = full.lastIndexOf('\n', (nlIdx - 1).coerceAtLeast(0)).let { if (it < 0) 0 else it + 1 }
        val prevLine = full.substring(ls, nlIdx)
        val cont = SlateCore.nativeSmartEnter(prevLine)
        if (cont == "__EXIT__") {
            suppressWatcher = true
            sourceEdit.text.delete(ls, (nlIdx + 1).coerceAtMost(sourceEdit.text.length))
            suppressWatcher = false
        } else if (cont.isNotEmpty()) {
            suppressWatcher = true
            sourceEdit.text.insert((nlIdx + 1).coerceAtMost(sourceEdit.text.length), cont)
            suppressWatcher = false
        }
    }

    private fun performUndo() {
        if (undoStack.isEmpty()) return
        redoStack.addLast(activeNoteContent)
        activeNoteContent = undoStack.removeLast()
        suppressWatcher = true
        sourceEdit.setText(activeNoteContent)
        suppressWatcher = false
        saveActiveNoteIfNeeded()
        renderActiveNote()
    }

    private fun commitImageAttrs(lineIdx: Int, newWidthPx: Int?, newAlign: String?) {
        val lines = activeNoteContent.split('\n').toMutableList()
        if (lineIdx !in lines.indices) return
        val raw = lines[lineIdx].trim()
        val m = Regex("^!\\[(.*?)]\\((.+?)\\)$").find(raw) ?: return
        val attrs = SlateCore.parseMediaAttrs(m.groupValues[1])
        val target = m.groupValues[2]
        val w = newWidthPx ?: attrs.widthPx
        val al = newAlign ?: attrs.align
        lines[lineIdx] = SlateCore.nativeFormatMediaEmbed(attrs.alt, w, al, target)
        activeNoteContent = lines.joinToString("\n")
        saveActiveNoteIfNeeded()
        renderActiveNote()
    }

    private fun handleImageAction(lineIdx: Int, action: String) {
        when (action) {
            "small" -> commitImageAttrs(lineIdx, 220, null)
            "medium" -> commitImageAttrs(lineIdx, 320, null)
            "large" -> commitImageAttrs(lineIdx, 460, null)
            "full" -> commitImageAttrs(lineIdx, 700, null)
            "align_left" -> commitImageAttrs(lineIdx, null, "left")
            "align_center" -> commitImageAttrs(lineIdx, null, "center")
            "copy" -> {
                val target = imageTargetAtLine(lineIdx) ?: return
                val f = ExportHelper.resolveAsset(vaultRoot, activeNoteFile, target)
                ExportHelper.copyImageToClipboard(this, f)
                toast("Image copied")
            }
            "save" -> {
                val target = imageTargetAtLine(lineIdx) ?: return
                pendingSaveImageFile = ExportHelper.resolveAsset(vaultRoot, activeNoteFile, target)
                val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "image/png"
                    putExtra(Intent.EXTRA_TITLE, pendingSaveImageFile?.name ?: "image.png")
                }
                startActivityForResult(intent, REQ_PICK_SAVE_IMG)
            }
            "delete" -> {
                val lines = activeNoteContent.split('\n').toMutableList()
                if (lineIdx in lines.indices) {
                    lines.removeAt(lineIdx)
                    activeNoteContent = lines.joinToString("\n")
                    richView.clearSelection()
                    saveActiveNoteIfNeeded()
                    renderActiveNote()
                }
            }
        }
    }

    private fun imageTargetAtLine(lineIdx: Int): String? {
        val line = activeNoteContent.split('\n').getOrNull(lineIdx)?.trim() ?: return null
        return Regex("^!\\[(.*?)]\\((.+?)\\)$").find(line)?.groupValues?.get(2)
    }

    private fun pickImage() {
        val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
            type = "image/*"
            addCategory(Intent.CATEGORY_OPENABLE)
        }
        startActivityForResult(intent, REQ_PICK_IMAGE)
    }

    private fun importImageUri(uri: Uri) {
        val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return
        val mime = contentResolver.getType(uri) ?: "image/png"
        val ext = when {
            mime.contains("jpeg") || mime.contains("jpg") -> "jpg"
            mime.contains("webp") -> "webp"
            else -> "png"
        }
        SlateCore.unwrapResult(
            SlateCore.nativeVaultSaveAssetDedup(vaultRoot.absolutePath, ext, bytes)
        ).onSuccess { rel ->
            insertAtCursor("\n![Photo]($rel)\n")
            toast("Image added")
        }
    }

    private fun pasteClipboardImageOrText() {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val item = cm.primaryClip?.getItemAt(0) ?: run { toast("Clipboard empty"); return }
        val uri = item.uri
        if (uri != null) {
            val type = contentResolver.getType(uri).orEmpty()
            if (type.startsWith("image/")) {
                importImageUri(uri)
                return
            }
        }
        val txt = item.coerceToText(this)?.toString().orEmpty()
        if (txt.isNotEmpty()) insertAtCursor(txt)
    }

    private fun toggleVoiceRecording() {
        if (voice.recordingFile != null) {
            val rel = voice.stopRecording()
            if (rel != null) insertAtCursor("\n![Voice]($rel)\n")
            rebuildActionBar()
            toast("Voice memo saved")
            return
        }
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQ_MIC_PERM)
            return
        }
        runCatching { voice.startRecording(vaultRoot) }
            .onSuccess { rebuildActionBar(); toast("Recording… tap Mic to stop") }
            .onFailure { toast("Mic unavailable: ${it.message}") }
    }

    private fun togglePinActive() {
        val f = activeNoteFile ?: return
        activeNotePinned = !activeNotePinned
        activeNoteContent = SlateCore.nativeSetFrontmatterField(activeNoteContent, "pinned", if (activeNotePinned) "true" else "")
        SlateCore.nativeVaultSaveAtomic(f.absolutePath, activeNoteContent)
        rebuildActionBar(); refreshVault()
        toast(if (activeNotePinned) "Pinned" else "Unpinned")
    }

    private fun openOrCreateWikilink(target: String) {
        val found = SlateCore.nativeVaultResolveWikilink(vaultRoot.absolutePath, target)
        if (found.isNotEmpty()) {
            openNote(File(found), switchToEditor = true)
        } else {
            SlateCore.unwrapResult(
                SlateCore.nativeVaultCreateNote(vaultRoot.absolutePath, "", target, "# $target\n\n")
            ).onSuccess { p -> refreshVault(); openNote(File(p), switchToEditor = true) }
        }
    }

    private fun showSlashMenu(atPos: Int) {
        val labels = slashOptions.map { "${it.label}   (${it.hint})" }.toTypedArray()
        AlertDialog.Builder(this)
            .setTitle("Insert Block / Template")
            .setItems(labels) { _, which ->
                val opt = slashOptions[which]
                when (opt.id) {
                    "image" -> pickImage()
                    "sketch" -> SketchDialog(this, theme, vaultRoot, null) { _, rel -> insertAtCursor("\n![Sketch]($rel)\n") }.show()
                    "voice" -> toggleVoiceRecording()
                    else -> {
                        val exp = SlateCore.nativeSlashExpand(opt.id, todayIso())
                        if (sourceMode && atPos in 0..sourceEdit.text.length) {
                            val delStart = if (atPos < sourceEdit.text.length && sourceEdit.text[atPos] == '/') atPos else atPos
                            val delEnd = if (atPos < sourceEdit.text.length && sourceEdit.text[atPos] == '/') atPos + 1 else atPos
                            sourceEdit.text.replace(delStart, delEnd, exp)
                        } else {
                            insertAtCursor(exp)
                        }
                    }
                }
            }
            .show()
    }

    private fun showCommandPalette() {
        val labels = paletteCmds.map { it.label }.toTypedArray()
        AlertDialog.Builder(this)
            .setTitle("Commands")
            .setItems(labels) { _, which ->
                when (paletteCmds[which].id) {
                    "vault_new" -> createNewNote()
                    "new_folder" -> showNewFolderDialog("")
                    "insert_image" -> pickImage()
                    "insert_table" -> insertAtCursor(SlateCore.nativeSlashExpand("table", todayIso()))
                    "tpl_meeting" -> insertAtCursor(SlateCore.nativeSlashExpand("meeting", todayIso()))
                    "tpl_brief" -> insertAtCursor(SlateCore.nativeSlashExpand("brief", todayIso()))
                    "open_sketch" -> SketchDialog(this, theme, vaultRoot, null) { _, rel -> insertAtCursor("\n![Sketch]($rel)\n") }.show()
                    "voice_toggle" -> toggleVoiceRecording()
                    "export_pdf" -> exportPdfAndShare()
                    "share_menu" -> showShareMenu()
                    "lock_note" -> if (activeNoteEncrypted) showUnlockDialog() else showLockDialog()
                    "clean_md" -> switchToSource(!sourceMode, 0)
                    "find", "replace" -> showFindReplaceDialog()
                    "vault_tasks" -> { viewMode = "tasks"; mobileStage = 1; updatePaneVisibility(); refreshVault(); showTasks(true) }
                    "theme_paper" -> { theme = SlateCore.getTheme("paper"); prefs.edit().putString("theme", "paper").apply(); applyThemeChrome() }
                    "theme_sepia" -> { theme = SlateCore.getTheme("sepia"); prefs.edit().putString("theme", "sepia").apply(); applyThemeChrome() }
                    "theme_graphite" -> { theme = SlateCore.getTheme("graphite"); prefs.edit().putString("theme", "graphite").apply(); applyThemeChrome() }
                    "theme_oled" -> { theme = SlateCore.getTheme("oled"); prefs.edit().putString("theme", "oled").apply(); applyThemeChrome() }
                    "theme_cycle" -> cycleTheme()
                }
            }
            .show()
    }

    private fun showShareMenu() {
        val items = arrayOf("Export as PDF…", "Share PNG Card", "Copy Clean Text", "Share .md File")
        AlertDialog.Builder(this)
            .setTitle("Share & Export")
            .setItems(items) { _, which ->
                when (which) {
                    0 -> exportPdfAndShare()
                    1 -> {
                        val png = ExportHelper.exportNotePngCard(this, activeNoteContent, activeNoteTitle, activeNoteFile, vaultRoot, theme.id)
                        ExportHelper.shareFile(this, png, "image/png")
                    }
                    2 -> {
                        val clean = SlateCore.nativeCleanMarkdown(activeNoteContent, true)
                        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                        cm.setPrimaryClip(ClipData.newPlainText(activeNoteTitle, clean))
                        toast("Clean text copied")
                    }
                    3 -> {
                        val f = activeNoteFile ?: return@setItems
                        val dst = File(SlateFileProvider.shareDir(this), f.name)
                        dst.writeText(activeNoteContent, Charsets.UTF_8)
                        ExportHelper.shareFile(this, dst, "text/markdown")
                    }
                }
            }
            .show()
    }

    private fun exportPdfAndShare() {
        runCatching {
            ExportHelper.exportNotePdf(this, activeNoteContent, activeNoteTitle, activeNoteFile, vaultRoot)
        }.onSuccess { pdf ->
            toast("PDF saved: ${pdf.name}")
            ExportHelper.shareFile(this, pdf, "application/pdf")
        }.onFailure { toast("PDF export failed: ${it.message}") }
    }

    private fun showFindReplaceDialog() {
        val box = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(d(20), d(10), d(20), 0) }
        val qIn = EditText(this).apply { hint = "Find text…" }
        val rIn = EditText(this).apply { hint = "Replace with…" }
        box.addView(qIn); box.addView(rIn)
        AlertDialog.Builder(this)
            .setTitle("Find & Replace")
            .setView(box)
            .setPositiveButton("Replace All") { _, _ ->
                val q = qIn.text.toString()
                if (q.isNotEmpty()) {
                    val count = SlateCore.findAll(activeNoteContent, q, false, false).size
                    activeNoteContent = activeNoteContent.replace(q, rIn.text.toString(), ignoreCase = true)
                    saveActiveNoteIfNeeded(); renderActiveNote()
                    toast("Replaced $count matches")
                }
            }
            .setNeutralButton("Count") { _, _ ->
                val q = qIn.text.toString()
                val hits = SlateCore.findAll(activeNoteContent, q, false, false)
                toast("${hits.size} matches")
            }
            .setNegativeButton("Close", null)
            .show()
    }

    private fun showLockDialog() {
        val pass = EditText(this).apply {
            hint = "Enter passphrase"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        AlertDialog.Builder(this)
            .setTitle("Lock Note (AES-256-GCM)")
            .setView(pass)
            .setPositiveButton("Lock") { _, _ ->
                val pw = pass.text.toString()
                if (pw.isEmpty()) return@setPositiveButton
                runCatching {
                    activeNoteContent = NoteCrypto.encryptNote(activeNoteTitle, activeNoteContent, pw)
                    saveActiveNoteIfNeeded(); renderActiveNote(); refreshVault(); rebuildActionBar()
                    toast("Note locked (Windows compatible)")
                }.onFailure { toast("Lock failed: ${it.message}") }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showUnlockDialog() {
        val pass = EditText(this).apply {
            hint = "Enter passphrase"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        AlertDialog.Builder(this)
            .setTitle("Unlock Note")
            .setView(pass)
            .setPositiveButton("Unlock") { _, _ ->
                runCatching {
                    activeNoteContent = NoteCrypto.decryptNote(activeNoteContent, pass.text.toString())
                    saveActiveNoteIfNeeded(); renderActiveNote(); refreshVault(); rebuildActionBar()
                    toast("Unlocked")
                }.onFailure { toast("Wrong passphrase") }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showNewFolderDialog(parentRel: String) {
        val inp = EditText(this).apply { hint = "Folder name" }
        AlertDialog.Builder(this)
            .setTitle(if (parentRel.isEmpty()) "New Folder" else "New Subfolder")
            .setView(inp)
            .setPositiveButton("Create") { _, _ ->
                val name = inp.text.toString().trim()
                if (name.isEmpty()) return@setPositiveButton
                SlateCore.unwrapResult(SlateCore.nativeVaultCreateFolder(vaultRoot.absolutePath, parentRel, name))
                    .onSuccess { refreshVault(); toast("Folder created") }
                    .onFailure { toast(it.message ?: "Error") }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showMoveFolderDialog() {
        val f = activeNoteFile ?: return
        val names = listOf("All Notes (Root)") + snapshot.folders.map { it.relPath }
        AlertDialog.Builder(this)
            .setTitle("Move to Folder")
            .setItems(names.toTypedArray()) { _, which ->
                val targetRel = if (which == 0) "" else snapshot.folders[which - 1].relPath
                SlateCore.unwrapResult(SlateCore.nativeVaultMoveNote(vaultRoot.absolutePath, f.absolutePath, targetRel))
                    .onSuccess { np ->
                        activeNoteFile = File(np); refreshVault(); renderActiveNote(); toast("Moved note")
                    }
            }
            .show()
    }

    private fun showNoteCardMenu(n: VaultNote) {
        val items = arrayOf(
            "Open",
            if (n.pinned) "Unpin" else "Pin",
            "Move to Folder",
            "Export PDF",
            if (n.trashed) "Restore" else "Move to Trash",
        )
        AlertDialog.Builder(this)
            .setTitle(n.title)
            .setItems(items) { _, which ->
                when (which) {
                    0 -> openNote(File(n.absPath), true)
                    1 -> {
                        SlateCore.nativeVaultSetMeta(n.absPath, "pinned", if (n.pinned) "" else "true")
                        refreshVault()
                    }
                    2 -> { activeNoteFile = File(n.absPath); showMoveFolderDialog() }
                    3 -> { openNote(File(n.absPath), false); exportPdfAndShare() }
                    4 -> {
                        if (n.trashed) SlateCore.nativeVaultRestoreNote(vaultRoot.absolutePath, n.absPath)
                        else SlateCore.nativeVaultTrashNote(vaultRoot.absolutePath, n.absPath)
                        refreshVault()
                    }
                }
            }
            .show()
    }

    private fun showFolderMenu(f: VaultFolder) {
        val items = arrayOf("New Note Here", "New Subfolder", "Rename", "Delete Folder")
        AlertDialog.Builder(this)
            .setTitle(f.name)
            .setItems(items) { _, which ->
                when (which) {
                    0 -> createNewNote(f.relPath)
                    1 -> showNewFolderDialog(f.relPath)
                    2 -> {
                        val inp = EditText(this).apply { setText(f.name) }
                        AlertDialog.Builder(this)
                            .setTitle("Rename Folder")
                            .setView(inp)
                            .setPositiveButton("Rename") { _, _ ->
                                SlateCore.unwrapResult(SlateCore.nativeVaultRenameFolder(vaultRoot.absolutePath, f.relPath, inp.text.toString()))
                                    .onSuccess { refreshVault() }
                            }
                            .setNegativeButton("Cancel", null)
                            .show()
                    }
                    3 -> {
                        SlateCore.nativeVaultDeleteFolder(vaultRoot.absolutePath, f.relPath)
                        if (activeFolderRel == f.relPath) { viewMode = "all"; activeFolderRel = "" }
                        refreshVault(); toast("Folder moved to Trash")
                    }
                }
            }
            .show()
    }

    private fun showImageMenu(lineIdx: Int) {
        val items = arrayOf("Size: Small", "Size: Medium", "Size: Large", "Size: Full", "Align Left", "Align Center", "Copy Image", "Save Image As…", "Delete Image")
        val acts = arrayOf("small", "medium", "large", "full", "align_left", "align_center", "copy", "save", "delete")
        AlertDialog.Builder(this)
            .setTitle("Image")
            .setItems(items) { _, w -> handleImageAction(lineIdx, acts[w]) }
            .show()
    }

    private fun showEditorMenu() {
        val items = arrayOf("Edit Markdown", "Insert Table (3×3)", "Meeting Notes Template", "Project Brief Template", "Insert Photo…", "Draw Sketch", "Export as PDF…")
        AlertDialog.Builder(this)
            .setTitle("Actions")
            .setItems(items) { _, w ->
                when (w) {
                    0 -> switchToSource(true, 0)
                    1 -> insertAtCursor(SlateCore.nativeSlashExpand("table", todayIso()))
                    2 -> insertAtCursor(SlateCore.nativeSlashExpand("meeting", todayIso()))
                    3 -> insertAtCursor(SlateCore.nativeSlashExpand("brief", todayIso()))
                    4 -> pickImage()
                    5 -> SketchDialog(this, theme, vaultRoot, null) { _, rel -> insertAtCursor("\n![Sketch]($rel)\n") }.show()
                    6 -> exportPdfAndShare()
                }
            }
            .show()
    }

    private fun showLightbox(file: File) {
        val bmp = ExportHelper.decodeBitmapSampled(file, 2000) ?: return
        val dlg = Dialog(this, android.R.style.Theme_Black_NoTitleBar_Fullscreen)
        dlg.requestWindowFeature(Window.FEATURE_NO_TITLE)
        val iv = ImageView(this).apply {
            setImageBitmap(bmp)
            setBackgroundColor(Color.BLACK)
            scaleType = ImageView.ScaleType.FIT_CENTER
            setOnClickListener { dlg.dismiss() }
        }
        dlg.setContentView(iv)
        dlg.show()
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (resultCode != RESULT_OK || data?.data == null) return
        when (requestCode) {
            REQ_PICK_IMAGE -> importImageUri(data.data!!)
            REQ_PICK_SAVE_IMG -> {
                val src = pendingSaveImageFile ?: return
                contentResolver.openOutputStream(data.data!!)?.use { out ->
                    src.inputStream().use { it.copyTo(out) }
                }
                toast("Image saved")
            }
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (requestCode == REQ_MIC_PERM && grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) {
            toggleVoiceRecording()
        }
    }

    private fun sectionLabel(text: String) = TextView(this).apply {
        this.text = text; textSize = 10.5f; paint.isFakeBoldText = true; setTextColor(theme.textMuted)
        setPadding(d(4), d(8), d(4), d(4))
    }

    private fun iconButton(kind: SlateIcons.Kind, sizeDp: Int, filledAccent: Boolean = false, onClick: () -> Unit): ImageView =
        ImageView(this).apply {
            val fg = if (filledAccent) Color.WHITE else theme.textSecondary
            setImageDrawable(SlateIcons.drawable(kind, d(sizeDp / 2 + 2), fg))
            scaleType = ImageView.ScaleType.CENTER
            if (filledAccent) {
                background = GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(theme.accent) }
            }
            layoutParams = LinearLayout.LayoutParams(d(sizeDp), d(sizeDp))
            setOnClickListener { onClick() }
        }

    private fun todayIso(): String = SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())
    private fun toast(msg: String) = Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
}
