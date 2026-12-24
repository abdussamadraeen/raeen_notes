# Slate

Native Windows notes app in Rust (`std` + Win32 / Direct2D / DirectWrite / WIC / DirectComposition / DWM Mica). Plain UTF-8 Markdown files inside real OS folders, tiny binary, ~20 MB RAM, built for calm everyday writing, rich inline media, and clean CLI/MCP access.

## Build & Test

```powershell
cargo test --workspace --offline
cargo build --release --offline
```

Binary: `target\release\slate.exe`

## Architecture

- `core/` (`slate-core`, **0 external dependencies**):
  - `TextEngine` / `TextChunk`: Balanced B-Tree Piece-Tree Rope with `Arc` structural sharing, dual UTF-8 / UTF-16 / line-break indexing (CRLF seam exactness), AVX2 + SWAR scanning, and lazy tail indexing for multi-GB files.
  - `DisplayMap`: Visual wrap mapping, folding, and bookmark tracking.
  - `HistoryTree` & `SafetyLog`: Non-destructive branching undo/redo DAG plus CRC32C append-only crash recovery journal in `%LOCALAPPDATA%\Slate\recovery\`.
  - `TextFinder`: Zero-copy streaming literal search + linear-time Thompson NFA regex engine.
  - `VaultMeta`, `VectorSearch`, `MergeDiff`, `AiFormat`: YAML frontmatter, `#tags`, `[[WikiLinks]]`, `- [ ]` task toggling, media embeds (`![alt](target)`), AVX2 `int8` semantic hashing + RRF, 3-way merge, and offline smart formatting.
- `app/` (`slate`, **`slate-core` + `windows` + `windows-numerics` + Windows OS DLLs**):
  - `ScreenPainter`, `VaultPainter`, `NoteChrome` & `Icons`: D3D11 + DXGI Flip-model `DirectComposition` + Direct2D / DirectWrite renderer with 4 themes (`Paper` light default, `Sepia`, `Graphite`, `OLED`), calm 3-pane layout (`Folders` | `Note List` with `42x42` rounded image thumbnails | `Rich` writing sheet with top formatting bar & quiet word-count indicator), and full pixel-exact `RichDocLayout` + bidirectional UTF-16 clean/source mapping (`Ctrl+Alt+M`).
  - `MediaStore` & `InkStore`: WIC 32bpp PBGRA decoding & PNG encoding, Word-style `Ctrl+V` clipboard image paste (`PNG`, `CF_DIBV5`, `CF_DIB`, `CF_HDROP`) directly into `<vault>/assets/`, inline rounded-corner image/sketch/audio rendering, Lightbox preview, `Ctrl+C` pixel copy, interactive vector `Sketch` modal (`assets/*.ink.json`), `winmm.dll` voice recording/playback (`assets/*.wav`), and `Share` popover (`Copy Note as Image`, `Save Image As…`, `Save Note As…`, `Copy Plain Text`).
  - `VaultStore` & `CryptoLock`: Runtime-loaded `winsqlite3.dll` (`FTS5` BM25 + `WAL` + AVX2 `int8` hybrid search) stored in `%LOCALAPPDATA%\Slate\vault-index.db` over plain `.md` files and hierarchical OS folders with `.trash/` soft delete; optional Windows CNG (`bcrypt.dll`) AES-256-GCM + PBKDF2-SHA256 note locking (`SLATE-ENC-V1:`, excluded from search index when locked).
  - `FileReader`: Snapshots files `<= 16 MB` and closes handles immediately (zero file locks); maps larger files read-only; writes atomically via temp file + fsync + `ReplaceFileW`.
  - `LiveBridge` & `McpServer`: Per-user Named Pipe JSON IPC (`PIPE_REJECT_REMOTE_CLIENTS`) and stateless MCP (`2026-07-28`) stdio server (`slate mcp`).

## CLI, MCP & Live IPC

```powershell
slate read notes.md --lines 1:40 --json
slate write notes.md --text "hello"
slate edit notes.md --lines 2:3 --text "updated"
slate edit notes.md --replace old new
slate search notes.md "pattern" --regex --json
slate info notes.md --json
slate recover --list
slate bench 64

# Vault Notes, Export & Utilities
slate capture "Review Q3 design doc"
slate vault list --json
slate vault search "design doc" --json
slate vault tasks --json
slate vault new "Project Roadmap" --tag planning
slate format notes.txt
slate merge base.md ours.md theirs.md --out merged.md
slate export notes.md --out card.png --theme paper
slate crypto-info

# Official MCP (2026-07-28 JSON-RPC 2.0 stdio)
slate mcp

# Talk directly to a running GUI window
slate live status
slate live tabs
slate live open notes.md 12
slate live read 1:20
slate live append "new line`n"
slate live clean
slate live save
```
