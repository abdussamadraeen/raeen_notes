# Slate

Fast, zero-bloat native Windows 11 Markdown workspace built with Rust, `Direct2D`, `DirectWrite`, `WIC`, and `Win32`. Plain UTF-8 `.md` files stored inside real OS folders.

## Key Capabilities

- **3-Pane Calm Workspace**: Collapsible OS Folders & Tags rail (`Ctrl+\`), instant SQLite FTS5 Search & Note List (`All Notes`, `Pinned`, `Tasks`, `Trash`), and an elevated centered writing sheet across 4 presets (`Paper`, `Sepia`, `Graphite`, `Oled`).
- **Rich Markdown Sheet**: Headings (`#`–`###`), `**bold**`, `*italic*`, `~~strikethrough~~`, `==highlight==`, interactive `- [ ]` tasks, numbered lists (`1.`), callouts (`> [!NOTE]`), fenced code blocks with `Copy` pill, pipe tables with Tab cell navigation, clickable `[links](https://...)` (`Ctrl+Click`) and `[[WikiLinks]]`.
- **Interactive Media & Word-Style Images**: Paste screenshots/images directly from clipboard (`Ctrl+V`), drag-and-drop image files, select any image for **8 corner/edge resize handles** with aspect-ratio lock (`![alt|w=324,center](assets/...)`), floating size/alignment toolbar (`S / M / L / Full / Align / Copy / Save / Delete`), freehand Vector Sketchpad, and voice memos.
- **Native Multi-Page Export & Context Menus**: Right-click (`WM_RBUTTONUP`) menus for note cards, folders, images, and editor actions; `/slash` blocks and templates (`Table 3×3`, `Meeting Notes`, `Project Brief`); **Share → Export as PDF…** producing zero-dependency multi-page PDF 1.4 documents.

## Build & Run

```powershell
cargo test --workspace --offline
cargo build --release --offline
.\target\release\slate.exe
```

## CLI Commands

```powershell
slate.exe export .\note.md --out .\note.pdf
slate.exe export .\note.md --out .\note-card.png --theme paper
slate.exe bench 64
```
