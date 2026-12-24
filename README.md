# Slate

Fast, zero-bloat native **Windows 11** and **Android** Markdown workspace built around one shared zero-dependency Rust core (`slate-core`). Plain UTF-8 `.md` files stored in real OS folders so both platforms sync seamlessly.

## Twin-Shell Architecture (Update Both Together)

```text
core/       # Shared pure-Rust engine (0 external deps):
            # Piece Table, Search/RRF, Themes (theme_tokens.rs),
            # Commands & Templates (commands.rs), Ink format (ink_model.rs),
            # Rich Markdown AST & wrap/enter helpers (rich_doc.rs),
            # Vault folder/note/task filesystem ops (vault_fs.rs)
ffi/        # Zero-dependency JNI cdylib (libslate_jni.so, UTF-16 safe)
app/        # Native Windows 11 shell (Win32 / Direct2D / DirectWrite / WIC)
android/    # Native Android shell (Kotlin / Hardware Canvas / StaticLayout / PdfDocument)
scripts/    # One-command build scripts (build-android.ps1, build-all.ps1)
```

Change themes, slash commands, templates, Markdown parsing, inline wrap/unwrap, smart Enter, `.ink.json` format, or vault rules once in `core/` and rebuild both platforms together.

## Build & Run Commands

### Build & Test Both Platforms Simultaneously
```powershell
.\scripts\build-all.ps1
```

### Windows Only
```powershell
cargo test --workspace --offline
cargo build --release --offline
.\target\release\slate.exe
```

### Android Only (`arm64-v8a` APK)
```powershell
.\scripts\build-android.ps1 -BuildType release
```
Output: `android\app\build\outputs\apk\release\app-release.apk` (`~1.34 MB`, locally signed with debug keystore for sideloading via `adb install`).

```powershell
# Install onto a connected Android device:
& "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe" install -r .\android\app\build\outputs\apk\release\app-release.apk
```

## CLI Commands (Windows)

```powershell
slate.exe export .\note.md --out .\note.pdf
slate.exe export .\note.md --out .\note-card.png --theme paper
slate.exe bench 64
```
