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
  - `HistoryTree`: Non-destructive branching undo/redo DAG.
  - `SafetyLog`: CRC32C append-only crash recovery journal stored under `%LOCALAPPDATA%\Slate\recovery\`.
  - `TextFinder`: Zero-copy streaming literal search + linear-time Thompson NFA regex engine.
- `app/` (`slate`, **`slate-core` + `windows` only**):
  - `FileReader`: Snapshots files `<= 16 MB` and closes handles immediately (zero file locks); maps larger files read-only with full share flags; writes atomically via temp file + fsync + `ReplaceFileW`.
  - `ScreenPainter`: Direct2D / DirectWrite GPU renderer (visible lines only, ClearType body text, color emojis, complex scripts, Mica chrome, 3 themes: Graphite / Paper / OLED).
  - `LiveBridge`: Per-user Named Pipe JSON IPC (`PIPE_REJECT_REMOTE_CLIENTS`).

## CLI & Live IPC (AI / Scripts)

```powershell
slate read notes.md --lines 1:40 --json
slate write notes.md --text "hello"
slate edit notes.md --lines 2:3 --text "updated"
slate edit notes.md --replace old new
slate search notes.md "pattern" --regex --json
slate info notes.md --json
slate recover --list
slate bench 64

# Talk directly to a running GUI window
slate live status
slate live tabs
slate live open notes.md 12
slate live read 1:20
slate live append "new line`n"
slate live save
```
