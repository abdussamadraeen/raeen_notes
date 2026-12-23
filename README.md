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
  - `VaultMeta` & `VectorSearch`: YAML frontmatter, `#tags`, `[[WikiLinks]]`, `- [ ]` tasks, AVX2 `int8` semantic hashing, and Reciprocal Rank Fusion (RRF).
- `app/` (`slate`, **`slate-core` + `windows` only**):
  - `ScreenPainter` & `VaultPainter`: D3D11 + DXGI Flip-model `DirectComposition` + Direct2D / DirectWrite renderer (Win11 Mica, Clean Markdown, Split/Diff, Multi-Caret, Ephemeral Ghost tabs, collapsible `Ctrl+B` Vault Drawer, `Tasks`, `Boards`, `Calendar`, `Graph`, `/` Slash Menu, `[[WikiLinks]]`, Global Quick Capture `Ctrl+Alt+Space`).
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

# Official MCP (2026-07-28 JSON-RPC 2.0 stdio)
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
