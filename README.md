# Slate

Native Windows notepad in Rust (`std` + Win32 / Direct2D / DirectWrite / DWM Mica). Plain UTF-8 files, tiny footprint, 0% idle CPU, built for both humans and AI agents.

## Build & Test

```powershell
cargo test --offline
cargo build --release --offline
```

Binary: `target\release\slate.exe`

## Architecture

- `core/` (`slate-core`, **0 external dependencies**):
  - `TextEngine` / `TextChunk`: Balanced B-Tree Piece-Tree Rope with `Arc` structural sharing, dual UTF-8 / UTF-16 / line-break indexing (CRLF seam exactness), AVX2 + SWAR scanning, and lazy tail indexing for multi-GB files.
  - `DisplayMap`: Folding (`#` headings, fenced code, `{}`/`[]`), bookmarks, and chunked visual wrap mapping.
  - `DiffEngine` & `MacroRecorder`: Myers line diff and coalesced macro record/playback.
  - `HistoryTree`: Non-destructive branching undo/redo DAG.
  - `SafetyLog`: CRC32C append-only crash recovery journal stored under `%LOCALAPPDATA%\Slate\recovery\`.
  - `TextFinder`: Zero-copy streaming literal search + single-pass linear-time Thompson NFA regex engine.
  - `VaultMeta`, `VectorSearch`, `MergeDiff`, `MindMap`, `AiFormat`: YAML frontmatter, `#tags`, `[[WikiLinks]]`, `- [ ]` tasks, media embeds, word/read-time stats, AVX2 `int8` semantic hashing + RRF, 3-way line merge, bidirectional Markdown outline -> Mind Map layout, and offline Smart Formatter.
- `app/` (`slate`, **`slate-core` + `windows` + OS DLLs only**):
  - `ScreenPainter`, `VaultPainter`, `StudioViews` & `Icons`: D3D11 + DXGI Flip-model `DirectComposition` + Direct2D / DirectWrite renderer with 4 themes (`Graphite`, `Paper`, `Sepia`, `OLED`), 50 anti-aliased vector icons, Win11 Mica titlebar with Command Pill (`Ctrl+P`), slim Activity Rail, floating Editorial Markdown sheet with hidden YAML + interactive Properties Bar, `Tasks`, `Boards`, `Calendar` (split Month + Agenda), `Graph`, live cubic-Bezier `Mind Map`, `Vector Sketchpad` (Dot Grid / Ruled / Blank -> `assets/*.ink.json`), `Media & Assets` gallery, `Encrypted Vault`, `/` Slash Menu, `[[WikiLinks]]`, and Global Quick Capture (`Ctrl+Alt+Space`).
  - `CryptoLock`, `VoiceMemo` & `MediaStore`: Zero-dep Windows CNG (`bcrypt.dll`) AES-256-GCM + PBKDF2-SHA256 note encryption (`SLATE-ENC-V1:`, excluded from search when locked) + runtime PQC probe (`ML-KEM` / `ML-DSA`); `winmm.dll` MCI voice memo recording/playback; SHA-256 content-addressed drag-drop image dedup (`assets/<sha256_16>.<ext>`); offscreen Direct2D + WIC long shareable PNG card exporter.
  - `VaultStore`: Runtime-loaded `winsqlite3.dll` (`FTS5` BM25 + `WAL` + AVX2 `int8` vector hybrid search) stored in `%LOCALAPPDATA%\Slate\vault-index.db` over plain `.md` files with `.trash/` soft delete.
  - `FileReader`: Snapshots files `<= 16 MB` and closes handles immediately (zero file locks); maps larger files read-only with full share flags; writes atomically via temp file + fsync + `ReplaceFileW`.
  - `LiveBridge` & `McpServer`: Per-user Named Pipe JSON IPC (`PIPE_REJECT_REMOTE_CLIENTS`) and stateless MCP (`2026-07-28`) stdio server (`slate mcp`).

## CLI, MCP & Live IPC (AI / Scripts)

```powershell
slate read notes.md --lines 1:40 --json
slate write notes.md --text "hello"
slate edit notes.md --lines 2:3 --text "updated"
slate edit notes.md --replace old new
slate search notes.md "pattern" --regex --json
slate info notes.md --json
slate recover --list
slate bench 64

# Vault Notes & Quick Capture (plain .md + winsqlite3.dll FTS5 + AVX2 RRF)
slate capture "Review Q3 design doc"
slate vault list --json
slate vault search "design doc" --json
slate vault tasks --json
slate vault new "Project Roadmap" --board Active --tag planning

# Slate Studio: Smart Format, 3-Way Merge, PNG Card Export & Crypto Probe
slate format notes.txt
slate merge base.md ours.md theirs.md --out merged.md
slate export notes.md --out card.png --theme graphite
slate crypto-info

# Official MCP (2026-07-28 JSON-RPC 2.0 stdio; includes slate_vault_format & slate_vault_merge)
slate mcp

# Talk directly to a running GUI window
slate live status
slate live tabs
slate live open notes.md 12
slate live read 1:20
slate live ghost
slate live split side   # side | diff | off
slate live clean
slate live save
```
