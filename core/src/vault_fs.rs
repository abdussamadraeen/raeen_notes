use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::json_mini::Json;
use crate::rich_doc::clean_markdown_text;
use crate::text_engine::TextEngine;
use crate::vault_meta::{parse_note_metadata, set_frontmatter_field, toggle_task_line};
use crate::vector_search::{cosine_i8, embed_text_128, reciprocal_rank_fusion, VEC_DIM};

const MAX_SCAN_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct VaultFolderInfo {
    pub rel_path: String,
    pub name: String,
    pub depth: usize,
    pub note_count: usize,
}

#[derive(Clone, Debug)]
pub struct VaultNoteInfo {
    pub rel_path: String,
    pub abs_path: String,
    pub folder_rel: String,
    pub title: String,
    pub excerpt: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub pinned: bool,
    pub trashed: bool,
    pub encrypted: bool,
    pub first_image: Option<String>,
    pub word_count: usize,
    pub reading_mins: usize,
    pub open_tasks: usize,
    pub total_tasks: usize,
    pub mtime_ms: u64,
    pub vec: [i8; VEC_DIM],
}

#[derive(Clone, Debug)]
pub struct VaultTaskInfo {
    pub note_rel: String,
    pub note_abs: String,
    pub note_title: String,
    pub line_num: usize,
    pub done: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct VaultSnapshot {
    pub folders: Vec<VaultFolderInfo>,
    pub notes: Vec<VaultNoteInfo>,
    pub tags: Vec<(String, usize)>,
    pub tasks: Vec<VaultTaskInfo>,
}

fn rel_slash(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn mtime_millis(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub fn save_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("note");
    let pid = std::process::id();
    let tmp = parent.join(format!(".{fname}.{pid}.slate-tmp"));
    let write_res = (|| -> Result<(), String> {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create temp failed: {e}"))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("write failed: {e}"))?;
        let _ = f.sync_all();
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, path)
        .or_else(|_| {
            let _ = fs::remove_file(path);
            fs::rename(&tmp, path).map_err(|e| format!("atomic rename failed: {e}"))
        })
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e
        })
}

fn has_any_live_markdown(dir: &Path, root: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return false };
    for entry in rd.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if p.is_dir() {
            if matches!(name.as_str(), ".trash" | "assets" | "exports" | ".git" | "templates") {
                continue;
            }
            if has_any_live_markdown(&p, root) {
                return true;
            }
        } else if p.extension().and_then(|s| s.to_str()).is_some_and(|s| {
            s.eq_ignore_ascii_case("md")
                || s.eq_ignore_ascii_case("markdown")
                || s.eq_ignore_ascii_case("txt")
        }) {
            if p.parent() == Some(root) || p.strip_prefix(root).is_ok() {
                return true;
            }
        }
    }
    false
}

fn png_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn push_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let crc = png_crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn write_atelier_banner_png(path: &Path) -> Result<(), String> {
    let w: u32 = 520;
    let h: u32 = 164;
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);

    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t.clamp(0.0, 1.0);
    let mix = |c1: [f32; 3], c2: [f32; 3], t: f32| -> [f32; 3] {
        [lerp(c1[0], c2[0], t), lerp(c1[1], c2[1], t), lerp(c1[2], c2[2], t)]
    };

    for y in 0..h {
        raw.push(0); // filter: none
        let fy = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            // Warm studio coral-amber gradient backdrop (matches the Raeen Notes logo palette)
            let top = mix([251.0, 191.0, 114.0], [244.0, 114.0, 89.0], fx);
            let bot = mix([234.0, 120.0, 86.0], [219.0, 74.0, 102.0], fx);
            let mut col = mix(top, bot, fy);

            // Soft diagonal specular sheen
            let sheen = (1.0 - ((fx * 0.72 + fy * 0.55) - 0.34).abs() * 3.1).max(0.0);
            col = mix(col, [255.0, 245.0, 224.0], sheen * 0.24);

            // Subtle ambient dot matrix texture across backdrop
            let gx = x % 20;
            let gy = y % 20;
            if gx == 10 && gy == 10 {
                col = mix(col, [255.0, 255.0, 255.0], 0.14);
            }

            // Rounded floating paper sheet card in center
            let (cx0, cy0, cx1, cy1, cr) = (44.0_f32, 22.0_f32, 476.0_f32, 144.0_f32, 14.0_f32);
            let signed_rr = |px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| -> f32 {
                let hx = (x1 - x0) * 0.5;
                let hy = (y1 - y0) * 0.5;
                let qx = (px - (x0 + hx)).abs() - (hx - r);
                let qy = (py - (y0 + hy)).abs() - (hy - r);
                (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r
            };

            // Card drop shadow
            let d_sh = signed_rr(x as f32, y as f32 - 5.0, cx0, cy0, cx1, cy1, cr);
            if d_sh < 10.0 {
                let sh_a = ((10.0 - d_sh) / 14.0).clamp(0.0, 1.0) * 0.24;
                col = mix(col, [90.0, 32.0, 26.0], sh_a);
            }

            // Back tilted-offset glass sheet
            let d_back = signed_rr(x as f32 - 6.0, y as f32 + 3.0, cx0 + 10.0, cy0 - 3.0, cx1 + 2.0, cy1 - 3.0, cr);
            if d_back < 0.8 {
                col = mix(col, [255.0, 250.0, 245.0], 0.34);
            }

            // Foreground archival cream sheet
            let d_card = signed_rr(x as f32, y as f32, cx0, cy0, cx1, cy1, cr);
            if d_card <= 0.8 {
                let edge_aa = (0.8 - d_card).clamp(0.0, 1.0);
                let mut paper = mix([255.0, 253.0, 249.0], [248.0, 242.0, 234.0], fy);
                // Top bookmark coral-amber ribbon
                if (y as f32) >= cy0 && (y as f32) <= cy0 + 4.0 && (x as f32) >= cx0 + 28.0 && (x as f32) <= cx0 + 132.0 {
                    let bt = ((x as f32) - (cx0 + 28.0)) / 104.0;
                    paper = mix([234.0, 88.0, 68.0], [249.0, 168.0, 74.0], bt);
                }
                // Crisp minimalist heading + ruled note bars
                let d_title = signed_rr(x as f32, y as f32, 74.0, 48.0, 258.0, 61.0, 6.0);
                let d_l1 = signed_rr(x as f32, y as f32, 74.0, 76.0, 318.0, 82.0, 3.0);
                let d_l2 = signed_rr(x as f32, y as f32, 74.0, 92.0, 286.0, 98.0, 3.0);
                let d_l3 = signed_rr(x as f32, y as f32, 74.0, 108.0, 236.0, 114.0, 3.0);
                if d_title < 0.8 {
                    paper = mix(paper, [39.0, 43.0, 56.0], (0.8 - d_title).clamp(0.0, 1.0) * 0.90);
                } else if d_l1 < 0.8 || d_l2 < 0.8 || d_l3 < 0.8 {
                    let dm = d_l1.min(d_l2).min(d_l3);
                    paper = mix(paper, [160.0, 148.0, 138.0], (0.8 - dm).clamp(0.0, 1.0) * 0.45);
                }
                // Coral-amber pill tag badge on top right of sheet
                let d_pill = signed_rr(x as f32, y as f32, 372.0, 44.0, 446.0, 66.0, 11.0);
                if d_pill < 0.8 {
                    paper = mix(paper, [254.0, 232.0, 218.0], (0.8 - d_pill).clamp(0.0, 1.0));
                }
                // Sweeping golden-coral ink signature flourish on lower right
                if x >= 270 && x <= 448 {
                    let t = (x as f32 - 270.0) / 178.0;
                    let wave_y = 112.0 + (t * std::f32::consts::PI * 2.1).sin() * 11.0 * (1.0 - t * 0.35);
                    let dist = (y as f32 - wave_y).abs();
                    if dist < 2.6 {
                        let ink = mix([245.0, 158.0, 11.0], [225.0, 72.0, 92.0], t);
                        paper = mix(paper, ink, ((2.6 - dist) / 2.2).clamp(0.0, 1.0));
                    }
                }
                // Stylized subtle tilted fountain pen silhouette dot accent
                let dx = x as f32 - 446.0;
                let dy = y as f32 - 112.0;
                let dist_dot = dx.hypot(dy);
                if dist_dot < 5.5 {
                    paper = mix(paper, [234.0, 88.0, 68.0], ((5.5 - dist_dot) / 2.0).clamp(0.0, 1.0));
                }
                col = mix(col, paper, edge_aa);
            }

            raw.push(col[0].round().clamp(0.0, 255.0) as u8);
            raw.push(col[1].round().clamp(0.0, 255.0) as u8);
            raw.push(col[2].round().clamp(0.0, 255.0) as u8);
        }
    }

    // Wrap raw scanlines in valid uncompressed zlib stream (deflate stored blocks)
    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: fastest, valid check bits
    let mut off = 0usize;
    while off < raw.len() {
        let end = (off + 65535).min(raw.len());
        let chunk = &raw[off..end];
        let bfinal = if end == raw.len() { 1u8 } else { 0u8 };
        zlib.push(bfinal);
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
        off = end;
    }
    zlib.extend_from_slice(&png_adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(2); // color type: RGB
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);

    fs::write(path, png).map_err(|e| format!("write banner failed: {e}"))
}

fn write_atelier_sketch(path: &Path) -> Result<(), String> {
    use crate::ink_model::{encode_ink_json, InkStroke};

    let rounded_box = |x: f32, y: f32, w: f32, h: f32| -> Vec<(f32, f32)> {
        let r = 14.0_f32;
        vec![
            (x + r, y), (x + w - r, y), (x + w, y + r),
            (x + w, y + h - r), (x + w - r, y + h), (x + r, y + h),
            (x, y + h - r), (x, y + r), (x + r, y),
        ]
    };
    let strokes = vec![
        // Soft highlighter backdrop bands behind the three architecture boxes
        InkStroke { color_rgb: 0xFDE68A, width: 28.0, alpha: 0.45, kind: 4, points: vec![(52.0, 126.0), (196.0, 126.0)], widths: vec![] },
        InkStroke { color_rgb: 0xBFDBFE, width: 28.0, alpha: 0.45, kind: 4, points: vec![(282.0, 126.0), (458.0, 126.0)], widths: vec![] },
        InkStroke { color_rgb: 0xBBF7D0, width: 28.0, alpha: 0.45, kind: 4, points: vec![(536.0, 126.0), (688.0, 126.0)], widths: vec![] },
        // Three boxes: Vault (.md) -> slate-core -> Windows / Android
        InkStroke { color_rgb: 0xEA580C, width: 3.4, alpha: 1.0, kind: 0, points: rounded_box(42.0, 74.0, 166.0, 108.0), widths: vec![] },
        InkStroke { color_rgb: 0x2563EB, width: 3.6, alpha: 1.0, kind: 1, points: rounded_box(272.0, 66.0, 196.0, 124.0), widths: vec![] },
        InkStroke { color_rgb: 0x0D9488, width: 3.4, alpha: 1.0, kind: 0, points: rounded_box(526.0, 74.0, 172.0, 108.0), widths: vec![] },
        // Connecting sweeping ink arrows
        InkStroke { color_rgb: 0x1E293B, width: 3.0, alpha: 0.92, kind: 1, points: vec![(212.0, 128.0), (242.0, 120.0), (266.0, 128.0)], widths: vec![] },
        InkStroke { color_rgb: 0x1E293B, width: 3.0, alpha: 0.92, kind: 1, points: vec![(252.0, 114.0), (268.0, 128.0), (252.0, 141.0)], widths: vec![] },
        InkStroke { color_rgb: 0x1E293B, width: 3.0, alpha: 0.92, kind: 1, points: vec![(474.0, 128.0), (500.0, 120.0), (520.0, 128.0)], widths: vec![] },
        InkStroke { color_rgb: 0x1E293B, width: 3.0, alpha: 0.92, kind: 1, points: vec![(506.0, 114.0), (522.0, 128.0), (506.0, 141.0)], widths: vec![] },
        // Decorative hand-sketched card lines inside boxes
        InkStroke { color_rgb: 0x9A3412, width: 2.8, alpha: 0.85, kind: 0, points: vec![(74.0, 112.0), (176.0, 112.0)], widths: vec![] },
        InkStroke { color_rgb: 0x9A3412, width: 2.2, alpha: 0.65, kind: 0, points: vec![(74.0, 134.0), (154.0, 134.0)], widths: vec![] },
        InkStroke { color_rgb: 0x1D4ED8, width: 3.2, alpha: 0.9, kind: 0, points: vec![(306.0, 108.0), (434.0, 108.0)], widths: vec![] },
        InkStroke { color_rgb: 0x1D4ED8, width: 2.4, alpha: 0.7, kind: 0, points: vec![(306.0, 132.0), (412.0, 132.0)], widths: vec![] },
        InkStroke { color_rgb: 0x1D4ED8, width: 2.4, alpha: 0.7, kind: 0, points: vec![(306.0, 154.0), (390.0, 154.0)], widths: vec![] },
        InkStroke { color_rgb: 0x0F766E, width: 2.8, alpha: 0.85, kind: 0, points: vec![(558.0, 112.0), (664.0, 112.0)], widths: vec![] },
        InkStroke { color_rgb: 0x0F766E, width: 2.2, alpha: 0.65, kind: 0, points: vec![(558.0, 134.0), (642.0, 134.0)], widths: vec![] },
        // Bottom artistic Bezier ink wave + accent loop showing smooth fountain curve rendering
        InkStroke {
            color_rgb: 0xE11D48,
            width: 3.8,
            alpha: 0.88,
            kind: 3,
            points: (0..=28)
                .map(|i| {
                    let t = i as f32 / 28.0;
                    let x = 64.0 + t * 612.0;
                    let y = 278.0 + (t * std::f32::consts::PI * 3.0).sin() * 28.0 * (1.0 - t * 0.2);
                    (x, y)
                })
                .collect(),
            widths: vec![],
        },
        InkStroke {
            color_rgb: 0xF59E0B,
            width: 5.5,
            alpha: 0.65,
            kind: 4,
            points: (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    (118.0 + t * 504.0, 326.0 + (t * std::f32::consts::PI * 2.0).cos() * 12.0)
                })
                .collect(),
            widths: vec![],
        },
        // Hand-drawn checkmark badge
        InkStroke {
            color_rgb: 0x16A34A,
            width: 4.0,
            alpha: 0.95,
            kind: 0,
            points: vec![(342.0, 360.0), (362.0, 382.0), (402.0, 336.0)],
            widths: vec![],
        },
    ];
    fs::write(path, encode_ink_json(&strokes).as_bytes())
        .map_err(|e| format!("write sketch failed: {e}"))
}

pub fn seed_welcome_vault(vault_root: &Path) -> Result<(), String> {
    fs::create_dir_all(vault_root).map_err(|e| format!("create vault root failed: {e}"))?;
    let marker = vault_root.join(".raeen-seeded");
    if marker.exists() {
        return Ok(());
    }
    if has_any_live_markdown(vault_root, vault_root) {
        let _ = fs::write(&marker, b"1");
        return Ok(());
    }

    let showcase = vault_root.join("Feature Showcase");
    let work = vault_root.join("Work");
    let personal = vault_root.join("Personal");
    let templates = vault_root.join("Templates");
    let assets = vault_root.join("assets");
    for d in [&showcase, &work, &personal, &templates, &assets] {
        fs::create_dir_all(d).map_err(|e| format!("{e}"))?;
    }

    let _ = write_atelier_banner_png(&assets.join("studio-banner.png"));
    let _ = write_atelier_sketch(&assets.join("atelier-sketch.ink.json"));

    let welcome = "\
---
pinned: true
tags: [welcome, guide]
---

# Welcome to Raeen Notes

![Atelier Studio Banner|width=520|align=center](assets/studio-banner.png)

A calm, fast personal notebook designed for focused writing — your notes stay safely on your device inside real folders, ready for **Windows** and **Android** with zero lock-in.

> [!TIP] Press `Ctrl+P` to jump to any note or command, type `/` on any line for quick blocks, or press `F11` for distraction-free Reading Mode.

## What's Inside This Starter Notebook
| Note | What You Can Try | Folder |
| :--- | :---: | ---: |
| [[Feature Showcase/Rich Formatting & Colors]] | Headings, Colors, Alignment, Code | Showcase |
| [[Feature Showcase/Tables & Spreadsheets]] | Aligned Tables & Spreadsheet Paste | Showcase |
| [[Feature Showcase/Media, Sketch & Diagrams]] | Photos, Captions, Sketches & Text Scan | Showcase |
| [[Feature Showcase/Privacy & Locked Notes]] | Password-Locking Private Notes | Showcase |
| [[Work/Product Roadmap & Meeting]] | Meeting Notes, Actions & Links | Work |
| [[Personal/Tasks & Daily Habits]] | Checklists & Everyday Routines | Personal |

## Quick Tour Checklist
1. Try any formatting button in the floating toolbar above
2. Switch page styles (blank, ruled, grid, dots) or fonts from **Style**
3. Explore **Gallery View** or **Tasks** from the left sidebar

- [x] Starter notebook created with sample image & sketch
- [ ] Open a note on the left to explore each feature
- [ ] Try switching themes from the top-right theme switcher
- [ ] Open [[Work/Project Brief]] and check **Backlinks**
";
    let _ = save_file_atomic(&vault_root.join("Welcome to Raeen Notes.md"), welcome);

    let rich = "\
---
tags: [guide, formatting, typography]
---

# Rich Formatting & Colors

## Headings & Hierarchy
### Subheading Level 3
#### Section Level 4

Every inline style works cleanly together: **bold**, *italic*, ***bold italic***, <u>underlined</u>, ~~strikethrough~~, ==highlighted==, and `inline code`.

## Text Colors
Highlight key ideas with subtle accent colors: <span style=\"color:#DC2626\">Important Note</span>, <span style=\"color:#EA580C\">Warm Amber</span>, <span style=\"color:#16A34A\">Completed</span>, <span style=\"color:#2563EB\">Reference</span>, and <span style=\"color:#7C3AED\">Insight</span>.

## Paragraph Alignment
Centered pull quote for editorial rhythm. <!-- align:center -->

Right-aligned sign-off — Raeen Notes. <!-- align:right -->

Justified copy keeps longer essays aligned along both left and right page margins so reading on wide screens feels calm, balanced, and easy on the eyes. <!-- align:justify -->

## Callouts & Notes
> [!NOTE] Clean View hides formatting symbols while keeping your notes easy to edit and share anywhere.

> [!WARNING] Click **Source** on the top right anytime you want to view or edit the raw formatting text.

> [!STICKY] Quick tip: Press `Alt+Shift+F` to tidy up pasted drafts with Smart Format.

```
Tip: You can keep code snippets, commands, or checklists cleanly formatted right inside any note.
```

---

Return to [[Welcome to Raeen Notes]] or browse [[Feature Showcase/Tables & Spreadsheets]].
";
    let _ = save_file_atomic(&showcase.join("Rich Formatting & Colors.md"), rich);

    let tables = "\
---
tags: [guide, tables]
---

# Tables & Spreadsheets

Click the **Table** button in the toolbar overflow menu for an interactive grid picker, right-click any cell to add or remove rows and columns, or copy rows from Excel / Google Sheets and use **Paste as Table**.

## Column Alignment Showcase
| Feature | Available | Feel |
| :--- | :---: | ---: |
| Left, Center & Right Columns | Yes | Instant |
| Special Symbols (`A\\|B`) | Safe | Clean |
| Extra Spaces in a Cell | Kept in Cell | Smooth |
| Copy From Spreadsheet | Ready | 1-Click |

## Studio Schedule
| Milestone | Owner | Status | Progress |
| :--- | :--- | :---: | ---: |
| Fresh Icon Set | Design | Done | 100% |
| Floating Glass Toolbar | UI | Done | 100% |
| Starter Notebook | QA | Ready | 100% |
| Mobile Sync Update | Mobile | Planned | Next |

## Sample Spreadsheet Rows (Try Copying & Paste as Table)
```text
Item\tQty\tPrice
Cotton Paper Pad\t2\t$14
Fountain Ink Bottle\t1\t$18
Brass Pen Clip\t3\t$9
```

See also [[Work/Project Brief]] and [[Welcome to Raeen Notes]].
";
    let _ = save_file_atomic(&showcase.join("Tables & Spreadsheets.md"), tables);

    let media = "\
---
tags: [guide, media, sketch]
---

# Media, Sketch & Diagrams

Photos and hand-drawn sketches are saved right alongside your notes — copy, paste, drag-drop, resize, align, add captions, crop, or extract text straight from an image.

## Centered & Sized Banner Image
![Atelier Studio Banner|width=500|align=center](assets/studio-banner.png)

> [!TIP] Right-click any image to **Edit Caption**, **Crop**, **Resize** (`25%` / `50%` / `75%` / `Full`), **Align**, **Copy Text (OCR)**, or **Save As**.

## Interactive Hand-Drawn Sketch
![Workflow Sketch](assets/atelier-sketch.ink.json)

Right-click the sketch above to re-open it in the **Drawing Studio** with Pen, Calligraphy, Pencil, Brush, Highlighter, Eraser, and Lasso Select.

Return to [[Welcome to Raeen Notes]].
";
    let _ = save_file_atomic(&showcase.join("Media, Sketch & Diagrams.md"), media);

    let enc_guide = "\
---
tags: [guide, privacy]
---

# Privacy & Locked Notes

Private notes stay on your computer and can be locked behind a password using the **Lock** button in the top-right toolbar.

## How Locking Works
- Click the **Lock** icon on any note and choose a password
- Locked notes hide their contents until unlocked again
- You can browse all locked items under **Locked** in the sidebar

## Adding Tags to Any Note
Simply type `#work`, `#ideas`, or `#personal/travel` anywhere in a note, or list them in a top note header block (`tags: [work, ideas]`). All tags automatically appear in the left sidebar for quick filtering.

Back to [[Welcome to Raeen Notes]].
";
    let _ = save_file_atomic(&showcase.join("Privacy & Locked Notes.md"), enc_guide);

    let meeting = "\
---
tags: [work, meeting, roadmap]
---

# Product Roadmap & Meeting

**Date:** 2027-01-01 · **Topic:** Release Planning

## Agenda
1. Review updated icons across toolbars and menus
2. Confirm paper sheet contrast in light and dark themes
3. Finalize checklist items for the next mobile release

## Decisions & Action Items
- [x] Update toolbar menu labels so every option matches its action
- [ ] Review all 10 appearance themes side by side
TODO: Share the visual tour note with testers
action: Double-check PDF annotation saving and rotation

## Cross-References
Linked notes: [[Welcome to Raeen Notes]] · [[Work/Project Brief]] · [[Feature Showcase/Tables & Spreadsheets]]
";
    let _ = save_file_atomic(&work.join("Product Roadmap & Meeting.md"), meeting);

    let brief = "\
---
tags: [work, planning]
---

# Project Brief

> [!NOTE] One calm workspace designed for fast writing across desktop and mobile.

## Goals
- Smooth, responsive writing even on large notes
- Private local storage inside simple folders you own
- Warm, tactile paper feel that stays easy on the eyes

## Milestones
| Phase | Status | Target |
| :--- | :---: | ---: |
| Writing Workspace | Ready | Done |
| Theme Gallery | Ready | Done |
| Mobile Polish | Planned | Next |

- [x] Organize starter notebook and sample template
- [ ] Review PDF export layout with annotated pages

See [[Work/Product Roadmap & Meeting]] and [[Welcome to Raeen Notes]].
";
    let _ = save_file_atomic(&work.join("Project Brief.md"), brief);

    let tasks = "\
---
tags: [personal, tasks, habits]
---

# Tasks & Daily Habits

Open **Tasks** in the left sidebar to see and check off tasks gathered from every note.

## Today
- [ ] Sketch a quick idea in the Drawing Studio
- [ ] Try switching between Paper, Sepia, Sage, and Midnight themes
- [x] Check off completed items right from the Tasks view

## Weekly Habits
- [ ] Back up your notes folder
- [ ] Review open action items from [[Work/Product Roadmap & Meeting]]
- [x] Keep notes tidy inside folders and tags
";
    let _ = save_file_atomic(&personal.join("Tasks & Daily Habits.md"), tasks);

    let reading = "\
---
tags: [personal, reading]
---

# Reading List

Quiet books, essays, and references worth revisiting.

- [x] *The Elements of Typographic Style* — Robert Bringhurst
- [ ] *The Design of Everyday Things* — Don Norman
- [ ] *Working in Public* — Nadia Eghbal

> [!NOTE] Highlight favorite passages with `==double equals==` so they stand out gently on the page.
";
    let _ = save_file_atomic(&personal.join("Reading List.md"), reading);

    let weekly_tpl = "\
---
tags: [template, review]
---

# {{title}} — {{date}}

## Wins This Week
- 

## Open Tasks to Roll Forward
- [ ] 

## Focus for Next Week
1. 
";
    let _ = save_file_atomic(&templates.join("Weekly Review.md"), weekly_tpl);
    let _ = fs::write(&marker, b"1");
    Ok(())
}

fn scan_dir(
    root: &Path,
    dir: &Path,
    is_trash_dir: bool,
    folders: &mut Vec<VaultFolderInfo>,
    notes: &mut Vec<VaultNoteInfo>,
    tasks: &mut Vec<VaultTaskInfo>,
    tag_counts: &mut BTreeMap<String, usize>,
) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name != ".trash" {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            if !is_trash_dir
                && (name.eq_ignore_ascii_case("assets") || name.eq_ignore_ascii_case("templates"))
            {
                continue;
            }
            if name == ".trash" {
                scan_dir(root, &path, true, folders, notes, tasks, tag_counts);
                continue;
            }
            if !is_trash_dir {
                let rel = rel_slash(root, &path);
                let depth = rel.matches('/').count();
                folders.push(VaultFolderInfo {
                    rel_path: rel,
                    name,
                    depth,
                    note_count: 0,
                });
            }
            scan_dir(root, &path, is_trash_dir, folders, notes, tasks, tag_counts);
            continue;
        }

        let is_md = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown") || e.eq_ignore_ascii_case("txt"))
            .unwrap_or(false);
        if !is_md || meta.len() > MAX_SCAN_FILE_BYTES {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else { continue };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
        let parsed = parse_note_metadata(&raw, stem);
        let rel = rel_slash(root, &path);
        let folder_rel = if is_trash_dir {
            String::new()
        } else {
            path.parent()
                .map(|p| if p == root { String::new() } else { rel_slash(root, p) })
                .unwrap_or_default()
        };
        let trashed = is_trash_dir || parsed.trashed;
        let first_image = parsed
            .images
            .first()
            .map(|t| resolve_note_asset(Some(&path), root, t).to_string_lossy().into_owned());
        let excerpt = clean_markdown_text(&parsed.excerpt, false);
        let open_tasks = parsed.tasks.iter().filter(|t| !t.done).count();
        let total_tasks = parsed.tasks.len();

        if !trashed {
            for tg in &parsed.tags {
                *tag_counts.entry(tg.clone()).or_insert(0) += 1;
            }
            for tk in &parsed.tasks {
                tasks.push(VaultTaskInfo {
                    note_rel: rel.clone(),
                    note_abs: path.to_string_lossy().into_owned(),
                    note_title: parsed.title.clone(),
                    line_num: tk.line_num,
                    done: tk.done,
                    text: clean_markdown_text(&tk.text, false),
                });
            }
        }

        let tag_joined = parsed.tags.join(" ");
        let vec = embed_text_128(&parsed.title, &tag_joined, &parsed.body);
        notes.push(VaultNoteInfo {
            rel_path: rel,
            abs_path: path.to_string_lossy().into_owned(),
            folder_rel,
            title: parsed.title,
            excerpt,
            tags: parsed.tags,
            links: parsed.links,
            pinned: parsed.pinned && !trashed,
            trashed,
            encrypted: parsed.encrypted,
            first_image,
            word_count: parsed.word_count,
            reading_mins: parsed.reading_mins,
            open_tasks,
            total_tasks,
            mtime_ms: mtime_millis(&meta),
            vec,
        });
    }
}

pub fn scan_vault(vault_root: &Path) -> VaultSnapshot {
    let _ = fs::create_dir_all(vault_root);
    let mut folders = Vec::new();
    let mut notes = Vec::new();
    let mut tasks = Vec::new();
    let mut tag_counts: BTreeMap<String, usize> = BTreeMap::new();
    scan_dir(vault_root, vault_root, false, &mut folders, &mut notes, &mut tasks, &mut tag_counts);

    for f in &mut folders {
        f.note_count = notes
            .iter()
            .filter(|n| !n.trashed && n.folder_rel == f.rel_path)
            .count();
    }
    folders.sort_by(|a, b| a.rel_path.to_ascii_lowercase().cmp(&b.rel_path.to_ascii_lowercase()));
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.mtime_ms.cmp(&a.mtime_ms))
    });
    tasks.sort_by(|a, b| a.done.cmp(&b.done).then_with(|| a.note_title.cmp(&b.note_title)));
    let mut tags: Vec<(String, usize)> = tag_counts.into_iter().collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    VaultSnapshot {
        folders,
        notes,
        tags,
        tasks,
    }
}

/// Hybrid lexical + AVX2/scalar semantic RRF search identical to Windows Slate.
pub fn filter_notes<'a>(
    snap: &'a VaultSnapshot,
    view: &str,
    folder_rel: &str,
    tag_filter: &str,
    query: &str,
) -> Vec<&'a VaultNoteInfo> {
    let q_trim = query.trim();
    let q_low = q_trim.to_ascii_lowercase();
    let base: Vec<&VaultNoteInfo> = snap
        .notes
        .iter()
        .filter(|n| match view {
            "trash" => n.trashed,
            "pinned" => !n.trashed && n.pinned,
            "locked" => !n.trashed && n.encrypted,
            "folder" => {
                !n.trashed
                    && (n.folder_rel == folder_rel
                        || (!folder_rel.is_empty()
                            && n.folder_rel.starts_with(&format!("{folder_rel}/"))))
            }
            _ => !n.trashed,
        })
        .filter(|n| {
            tag_filter.is_empty() || n.tags.iter().any(|t| t.eq_ignore_ascii_case(tag_filter))
        })
        .collect();

    if q_trim.is_empty() {
        return base;
    }

    let lex_hits: Vec<String> = base
        .iter()
        .filter(|n| {
            n.title.to_ascii_lowercase().contains(&q_low)
                || n.excerpt.to_ascii_lowercase().contains(&q_low)
                || n.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q_low))
                || n.rel_path.to_ascii_lowercase().contains(&q_low)
        })
        .map(|n| n.rel_path.clone())
        .collect();

    let q_vec = embed_text_128(q_trim, q_trim, q_trim);
    let mut sem_scored: Vec<(f32, &str)> = base
        .iter()
        .map(|n| (cosine_i8(&q_vec, &n.vec), n.rel_path.as_str()))
        .filter(|&(sc, _)| sc > 0.28)
        .collect();
    sem_scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let sem_refs: Vec<&str> = sem_scored.iter().take(40).map(|x| x.1).collect();
    let lex_refs: Vec<&str> = lex_hits.iter().map(|s| s.as_str()).collect();
    let fused = reciprocal_rank_fusion(&lex_refs, &sem_refs, 60.0);

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (id, _) in fused {
        if seen.insert(id) {
            if let Some(note) = base.iter().find(|n| n.rel_path == id) {
                out.push(*note);
            }
        }
    }
    out
}

/// Validates and normalizes a vault-relative subpath, rejecting `..`, drive prefixes,
/// UNC/root prefixes, and control characters.
pub fn sanitize_vault_rel(rel: &str, allow_empty: bool) -> Result<String, String> {
    let normalized = rel.trim().replace('\\', "/");
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err("empty relative path".to_owned())
        };
    }
    if normalized.starts_with("//") || normalized.contains(':') {
        return Err("invalid path prefix".to_owned());
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err("path traversal is not allowed".to_owned());
        }
        if seg.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')) {
            return Err("invalid path character".to_owned());
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

fn canonicalize_best_effort(path: &Path) -> Result<PathBuf, String> {
    let abs = if path.is_relative() {
        std::env::current_dir()
            .map_err(|e| format!("cwd failed: {e}"))?
            .join(path)
    } else {
        path.to_path_buf()
    };
    let mut existing = abs;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(|n| n.to_os_string()) else {
            return Err("path outside vault".to_owned());
        };
        if name == "." || name == ".." {
            return Err("path traversal is not allowed".to_owned());
        }
        tail.push(name);
        if !existing.pop() {
            return Err("path outside vault".to_owned());
        }
    }
    let mut resolved = fs::canonicalize(&existing).map_err(|e| format!("canonicalize failed: {e}"))?;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }
    Ok(resolved)
}

/// Ensures `candidate` (whether existing or to-be-created) resolves inside `vault_root`
/// after canonicalizing existing path components (defeating symlink/junction/.. escapes).
pub fn verify_inside_vault(vault_root: &Path, candidate: &Path) -> Result<PathBuf, String> {
    let canon_root = canonicalize_best_effort(vault_root)?;
    let canon_cand = canonicalize_best_effort(candidate)?;
    let rel = canon_cand
        .strip_prefix(&canon_root)
        .map_err(|_| "path escapes vault root".to_owned())?;
    if rel.as_os_str().is_empty() {
        Ok(vault_root.to_path_buf())
    } else {
        Ok(vault_root.join(rel))
    }
}

pub fn create_note_file(
    vault_root: &Path,
    folder_rel: &str,
    title: &str,
    body: &str,
) -> Result<PathBuf, String> {
    let clean_rel = sanitize_vault_rel(folder_rel, true)?;
    let dir = if clean_rel.is_empty() {
        vault_root.to_path_buf()
    } else {
        let first = clean_rel.split('/').next().unwrap_or("");
        if first.eq_ignore_ascii_case(".trash") || first.eq_ignore_ascii_case("assets") {
            return Err("cannot create notes inside reserved folder".to_owned());
        }
        vault_root.join(clean_rel.replace('/', std::path::MAIN_SEPARATOR_STR))
    };
    let dir = verify_inside_vault(vault_root, &dir)?;
    fs::create_dir_all(&dir).map_err(|e| format!("create dir failed: {e}"))?;
    let base = sanitize_filename(title);
    let mut cand = dir.join(format!("{base}.md"));
    let mut n = 2usize;
    while cand.exists() {
        cand = dir.join(format!("{base} {n}.md"));
        n += 1;
    }
    let content = if body.is_empty() {
        format!("# {base}\n\n")
    } else {
        body.to_owned()
    };
    save_file_atomic(&cand, &content)?;
    Ok(cand)
}

pub fn create_folder_rel(vault_root: &Path, parent_rel: &str, name: &str) -> Result<String, String> {
    let parent_clean = sanitize_vault_rel(parent_rel, true)?;
    let parent_top = parent_clean.split('/').next().unwrap_or("");
    if parent_top.eq_ignore_ascii_case(".trash") || parent_top.eq_ignore_ascii_case("assets") {
        return Err("reserved folder name".to_owned());
    }
    let raw_trim = name.trim();
    let clean = sanitize_filename(raw_trim);
    if raw_trim.eq_ignore_ascii_case(".trash")
        || raw_trim.eq_ignore_ascii_case("assets")
        || clean.eq_ignore_ascii_case(".trash")
        || clean.eq_ignore_ascii_case("assets")
    {
        return Err("reserved folder name".to_owned());
    }
    let dir = if parent_clean.is_empty() {
        vault_root.join(&clean)
    } else {
        vault_root
            .join(parent_clean.replace('/', std::path::MAIN_SEPARATOR_STR))
            .join(&clean)
    };
    let dir = verify_inside_vault(vault_root, &dir)?;
    fs::create_dir_all(&dir).map_err(|e| format!("create folder failed: {e}"))?;
    Ok(if parent_clean.is_empty() {
        clean
    } else {
        format!("{parent_clean}/{clean}")
    })
}

pub fn rename_folder_rel(vault_root: &Path, old_rel: &str, new_name: &str) -> Result<String, String> {
    let old_clean = sanitize_vault_rel(old_rel, false)?;
    let top = old_clean.split('/').next().unwrap_or("");
    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
        return Err("cannot rename reserved folder".to_owned());
    }
    let old_path = verify_inside_vault(
        vault_root,
        &vault_root.join(old_clean.replace('/', std::path::MAIN_SEPARATOR_STR)),
    )?;
    let parent = old_path.parent().unwrap_or(vault_root);
    let new_trim = new_name.trim();
    let clean_new = sanitize_filename(new_trim);
    if new_trim.eq_ignore_ascii_case(".trash")
        || new_trim.eq_ignore_ascii_case("assets")
        || clean_new.eq_ignore_ascii_case(".trash")
        || clean_new.eq_ignore_ascii_case("assets")
    {
        return Err("reserved folder name".to_owned());
    }
    let new_path = verify_inside_vault(vault_root, &parent.join(&clean_new))?;
    if new_path.exists() && new_path != old_path {
        return Err("A folder with that name already exists".to_owned());
    }
    fs::rename(&old_path, &new_path).map_err(|e| format!("rename folder failed: {e}"))?;
    Ok(match old_clean.rsplit_once('/') {
        Some((p, _)) => format!("{p}/{clean_new}"),
        None => clean_new,
    })
}

pub fn delete_folder_rel(vault_root: &Path, folder_rel: &str) -> Result<String, String> {
    let clean = sanitize_vault_rel(folder_rel, false)?;
    let top = clean.split('/').next().unwrap_or("");
    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
        return Err("cannot delete reserved folder".to_owned());
    }
    let src = verify_inside_vault(
        vault_root,
        &vault_root.join(clean.replace('/', std::path::MAIN_SEPARATOR_STR)),
    )?;
    if !src.is_dir() {
        return Err("folder not found".to_owned());
    }
    let trash = vault_root.join(".trash");
    fs::create_dir_all(&trash).map_err(|e| format!("{e}"))?;
    let name = src.file_name().ok_or_else(|| "invalid folder".to_owned())?;
    let base_name = name.to_string_lossy();
    let mut dst = trash.join(name);
    let mut n = 2usize;
    while dst.exists() {
        dst = trash.join(format!("{base_name} {n}"));
        n += 1;
    }
    fs::rename(&src, &dst).map_err(|e| format!("delete folder failed: {e}"))?;
    Ok(dst.to_string_lossy().into_owned())
}

pub fn move_note_to_folder(
    vault_root: &Path,
    note_path: &Path,
    folder_rel: &str,
) -> Result<PathBuf, String> {
    let src = verify_inside_vault(vault_root, note_path)?;
    let clean_rel = sanitize_vault_rel(folder_rel, true)?;
    let dir = if clean_rel.is_empty() {
        vault_root.to_path_buf()
    } else {
        let top = clean_rel.split('/').next().unwrap_or("");
        if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
            return Err("cannot move notes into reserved folder".to_owned());
        }
        vault_root.join(clean_rel.replace('/', std::path::MAIN_SEPARATOR_STR))
    };
    let dir = verify_inside_vault(vault_root, &dir)?;
    fs::create_dir_all(&dir).map_err(|e| format!("{e}"))?;
    let fname = src.file_name().ok_or_else(|| "invalid note name".to_owned())?;
    let mut dst = dir.join(fname);
    if dst == src {
        return Ok(dst);
    }
    if dst.exists() {
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
        let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("md");
        let mut n = 2usize;
        loop {
            dst = dir.join(format!("{stem} {n}.{ext}"));
            if !dst.exists() {
                break;
            }
            n += 1;
        }
    }
    fs::rename(&src, &dst).map_err(|e| format!("move note failed: {e}"))?;
    Ok(dst)
}

pub fn trash_note_file(vault_root: &Path, note_path: &Path) -> Result<PathBuf, String> {
    let src = verify_inside_vault(vault_root, note_path)?;
    let trash = vault_root.join(".trash");
    fs::create_dir_all(&trash).map_err(|e| format!("{e}"))?;
    let fname = src.file_name().ok_or_else(|| "invalid note name".to_owned())?;
    let mut dst = trash.join(fname);
    let mut n = 2usize;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
    let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("md");
    while dst.exists() {
        dst = trash.join(format!("{stem} {n}.{ext}"));
        n += 1;
    }
    fs::rename(&src, &dst).map_err(|e| format!("trash failed: {e}"))?;
    Ok(dst)
}

pub fn restore_note_file(vault_root: &Path, note_path: &Path) -> Result<PathBuf, String> {
    let src = verify_inside_vault(vault_root, note_path)?;
    let fname = src.file_name().ok_or_else(|| "invalid note name".to_owned())?;
    let mut dst = vault_root.join(fname);
    let mut n = 2usize;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
    let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("md");
    while dst.exists() {
        dst = vault_root.join(format!("{stem} {n}.{ext}"));
        n += 1;
    }
    fs::rename(&src, &dst).map_err(|e| format!("restore failed: {e}"))?;
    Ok(dst)
}

pub fn empty_trash_dir(vault_root: &Path) -> Result<usize, String> {
    let trash = vault_root.join(".trash");
    if !trash.exists() {
        return Ok(0);
    }
    let mut count = 0usize;
    if let Ok(entries) = fs::read_dir(&trash) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file() {
                if fs::remove_file(&p).is_ok() {
                    count += 1;
                }
            } else if p.is_dir() && fs::remove_dir_all(&p).is_ok() {
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn toggle_task_in_file(note_path: &Path, line_num: usize) -> Result<bool, String> {
    let raw = fs::read_to_string(note_path).map_err(|e| format!("{e}"))?;
    let mut eng = TextEngine::from_text(&raw);
    let new_done = toggle_task_line(&mut eng, line_num).ok_or_else(|| "not a task line".to_owned())?;
    save_file_atomic(note_path, &eng.to_string_full())?;
    Ok(new_done)
}

pub fn set_note_meta_in_file(
    note_path: &Path,
    key: &str,
    value: Option<&str>,
) -> Result<(), String> {
    let raw = fs::read_to_string(note_path).map_err(|e| format!("{e}"))?;
    let updated = set_frontmatter_field(&raw, key, value);
    save_file_atomic(note_path, &updated)
}

pub fn resolve_note_asset(note_path: Option<&Path>, vault_root: &Path, target: &str) -> PathBuf {
    let raw = target.trim();
    if raw.is_empty() || raw.starts_with("\\\\") || raw.starts_with("//") {
        return vault_root.join(".invalid-asset");
    }
    let clean = raw.replace('/', std::path::MAIN_SEPARATOR_STR);
    let rel = Path::new(&clean);
    let has_unsafe_component = rel.components().any(|c| {
        matches!(
            c,
            std::path::Component::Prefix(_)
                | std::path::Component::RootDir
                | std::path::Component::ParentDir
        )
    });
    if has_unsafe_component {
        return vault_root.join(".invalid-asset");
    }
    if let Some(np) = note_path {
        if let Some(dir) = np.parent() {
            let cand = dir.join(rel);
            if cand.exists() {
                if let Ok(safe) = verify_inside_vault(vault_root, &cand) {
                    return safe;
                }
            }
        }
    }
    let root_cand = vault_root.join(rel);
    if root_cand.exists() {
        if let Ok(safe) = verify_inside_vault(vault_root, &root_cand) {
            return safe;
        }
    }
    if let Some(fname) = rel.file_name() {
        let assets_cand = vault_root.join("assets").join(fname);
        if let Ok(safe) = verify_inside_vault(vault_root, &assets_cand) {
            return safe;
        }
    }
    vault_root.join(".invalid-asset")
}

pub fn resolve_wikilink(snap: &VaultSnapshot, target: &str) -> Option<String> {
    let q = target.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    snap.notes
        .iter()
        .find(|n| {
            !n.trashed
                && (n.title.to_ascii_lowercase() == q
                    || n.rel_path.trim_end_matches(".md").to_ascii_lowercase() == q
                    || n.rel_path
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(".md")
                        .to_ascii_lowercase()
                        == q)
        })
        .map(|n| n.abs_path.clone())
}

pub fn vault_snapshot_to_json(
    snap: &VaultSnapshot,
    view: &str,
    folder_rel: &str,
    tag_filter: &str,
    query: &str,
) -> String {
    let folders_arr: Vec<Json> = snap
        .folders
        .iter()
        .map(|f| {
            let mut o = Json::obj();
            o.insert("rel".to_owned(), Json::Str(f.rel_path.clone()));
            o.insert("name".to_owned(), Json::Str(f.name.clone()));
            o.insert("depth".to_owned(), Json::Int(f.depth as i64));
            o.insert("count".to_owned(), Json::Int(f.note_count as i64));
            Json::Obj(o)
        })
        .collect();

    let filtered = filter_notes(snap, view, folder_rel, tag_filter, query);
    let notes_arr: Vec<Json> = filtered
        .into_iter()
        .map(|n| {
            let mut o = Json::obj();
            o.insert("rel".to_owned(), Json::Str(n.rel_path.clone()));
            o.insert("abs".to_owned(), Json::Str(n.abs_path.clone()));
            o.insert("folder".to_owned(), Json::Str(n.folder_rel.clone()));
            o.insert("title".to_owned(), Json::Str(n.title.clone()));
            o.insert("excerpt".to_owned(), Json::Str(n.excerpt.clone()));
            o.insert("pinned".to_owned(), Json::Bool(n.pinned));
            o.insert("trashed".to_owned(), Json::Bool(n.trashed));
            o.insert("encrypted".to_owned(), Json::Bool(n.encrypted));
            if let Some(ref img) = n.first_image {
                o.insert("firstImage".to_owned(), Json::Str(img.clone()));
            }
            o.insert("words".to_owned(), Json::Int(n.word_count as i64));
            o.insert("mins".to_owned(), Json::Int(n.reading_mins as i64));
            o.insert("openTasks".to_owned(), Json::Int(n.open_tasks as i64));
            o.insert("totalTasks".to_owned(), Json::Int(n.total_tasks as i64));
            o.insert("mtime".to_owned(), Json::Int(n.mtime_ms as i64));
            o.insert(
                "tags".to_owned(),
                Json::Arr(n.tags.iter().map(|t| Json::Str(t.clone())).collect()),
            );
            Json::Obj(o)
        })
        .collect();

    let tags_arr: Vec<Json> = snap
        .tags
        .iter()
        .map(|(t, cnt)| {
            let mut o = Json::obj();
            o.insert("tag".to_owned(), Json::Str(t.clone()));
            o.insert("count".to_owned(), Json::Int(*cnt as i64));
            Json::Obj(o)
        })
        .collect();

    let tasks_arr: Vec<Json> = snap
        .tasks
        .iter()
        .map(|t| {
            let mut o = Json::obj();
            o.insert("noteRel".to_owned(), Json::Str(t.note_rel.clone()));
            o.insert("noteAbs".to_owned(), Json::Str(t.note_abs.clone()));
            o.insert("noteTitle".to_owned(), Json::Str(t.note_title.clone()));
            o.insert("line".to_owned(), Json::Int(t.line_num as i64));
            o.insert("done".to_owned(), Json::Bool(t.done));
            o.insert("text".to_owned(), Json::Str(t.text.clone()));
            Json::Obj(o)
        })
        .collect();

    let mut root = Json::obj();
    root.insert("folders".to_owned(), Json::Arr(folders_arr));
    root.insert("notes".to_owned(), Json::Arr(notes_arr));
    root.insert("tags".to_owned(), Json::Arr(tags_arr));
    root.insert("tasks".to_owned(), Json::Arr(tasks_arr));
    Json::Obj(root).to_json_string()
}

/// Pure-Rust deterministic asset filename hash (FNV-1a 64-bit) to deduplicate photos across devices.
pub fn asset_hash_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub fn save_asset_dedup(vault_root: &Path, ext: &str, bytes: &[u8]) -> Result<(PathBuf, String), String> {
    let assets = vault_root.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("create assets failed: {e}"))?;
    let clean_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let final_ext = if clean_ext.is_empty() { "png" } else { clean_ext.as_str() };
    let fname = format!("img-{}.{final_ext}", asset_hash_hex(bytes));
    let abs = assets.join(&fname);
    if !abs.exists() {
        fs::write(&abs, bytes).map_err(|e| format!("write asset failed: {e}"))?;
    }
    Ok((abs, format!("assets/{fname}")))
}
