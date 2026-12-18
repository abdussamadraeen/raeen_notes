# Slate Rules

- Keep `core/` dependency-free (`std` only). No third-party crates in `core/`.
- Keep `app/` limited to `slate-core` and official Microsoft `windows` bindings.
- Save user documents as plain UTF-8 files with atomic replace. Never drop sidecar files in user folders.
- Store crash journals (`*.slog`) and session state under `%LOCALAPPDATA%\Slate\`.
- Use plain-English names (`TextEngine`, `TextChunk`, `HistoryTree`, `SafetyLog`, `TextFinder`, `ScreenPainter`, `LiveBridge`, `FileReader`).
- Zero idle CPU: keep the Win32 loop event-driven (`GetMessageW`). Timers run only for active blink/scroll/toast.
- Zero UI clutter: no marketing copy, no unprompted sidebars, no bundled AI models inside the editor binary.
- Keep `slate.exe` scriptable for humans and AI via CLI subcommands and the per-user Named Pipe JSON bridge (`slate live`).
- Never split UTF-8 code points or `\r\n` pairs across piece boundaries.
- Run `cargo test --offline` after core changes and `cargo build --release --offline` before tagging.
