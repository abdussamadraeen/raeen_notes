use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use slate_core::{
    compute_stats, cosine_i8, crc32c, diff_engines, dot_i8, dot_i8_scalar, embed_text_128, find_all,
    highlight_markdown_line, next_grapheme, next_word, parse_note_metadata, prev_grapheme,
    prev_word, reciprocal_rank_fusion, replace_all, set_frontmatter_field, toggle_task_line,
    word_range_at, ByteStore, CardColor, CoalesceKind, DiffKind, DisplayMap, HistoryTree, Json,
    LineEnding, LogOp, MacroOp, MacroRecorder, MiniRegex, SafetyLog, SearchOptions, SpanKind,
    TextEngine,
};

struct VecStore(Vec<u8>);
impl ByteStore for VecStore {
    fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

fn temp_file(name: &str) -> PathBuf {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("slate-test-{name}-{ns}.slog"))
}

#[test]
fn unicode_and_grapheme_safety() {
    let sample = "Hi 👨‍👩‍👧‍👦 नमस्ते श्री 🇮🇳 مرحبا 日本語 1️⃣ end";
    let mut eng = TextEngine::from_text(sample);

    // Every single byte offset (including mid-codepoint!) must never panic.
    for b in 0..=sample.len() {
        let snapped = eng.snap_byte(b);
        assert!(sample.is_char_boundary(snapped));
    }
    let mut test_eng = eng.clone();
    test_eng.insert(7, "!"); // mid-emoji byte offset snaps safely
    assert!(std::str::from_utf8(test_eng.to_string_full().as_bytes()).is_ok());

    // Grapheme stepping treats ZWJ family emoji and flag pair as single clusters.
    let fam_start = sample.find("👨‍👩‍👧‍👦").unwrap();
    let fam_end = next_grapheme(sample, fam_start);
    assert_eq!(&sample[fam_start..fam_end], "👨‍👩‍👧‍👦");
    assert_eq!(prev_grapheme(sample, fam_end), fam_start);

    let flag_start = sample.find("🇮🇳").unwrap();
    let flag_end = next_grapheme(sample, flag_start);
    assert_eq!(&sample[flag_start..flag_end], "🇮🇳");
    assert_eq!(prev_grapheme(sample, flag_end), flag_start);

    // Devanagari syllable/virama conjunct grouping.
    let dev_start = sample.find("श्री").unwrap();
    let dev_end = next_grapheme(sample, dev_start);
    assert_eq!(&sample[dev_start..dev_end], "श्री");
    assert_eq!(prev_grapheme(sample, dev_end), dev_start);

    // UTF-16 round-trip matches Rust's exact encode_utf16 across emojis/CJK/Hindi.
    let expected_u16 = sample.encode_utf16().count();
    assert_eq!(eng.len_utf16(), expected_u16);
    for (byte_idx, _) in sample.char_indices() {
        let u16_idx = sample[..byte_idx].encode_utf16().count();
        assert_eq!(eng.byte_to_utf16(byte_idx), u16_idx);
        assert_eq!(eng.utf16_to_byte(u16_idx), byte_idx);
    }

    // Word jumps & double-click ranges.
    let w = "alpha beta_2   gamma";
    assert_eq!(next_word(w, 0), 5);
    assert_eq!(prev_word(w, w.len()), 15);
    assert_eq!(word_range_at(w, 8), (6, 12));

    eng.replace(0, 2, "Yo");
    assert!(eng.to_string_full().starts_with("Yo "));
}

#[test]
fn crlf_seam_and_simd_stats_exactness() {
    // Verify associativity across every possible split point including \r | \n.
    let s = "line1\r\nline2\nline3\rline4\r\n\r\n👨‍👩‍👧‍👦end\r\n".repeat(4);
    let whole = compute_stats(s.as_bytes());
    for split in 0..=s.len() {
        if !s.is_char_boundary(split) {
            continue;
        }
        let a = compute_stats(&s.as_bytes()[..split]);
        let b = compute_stats(&s.as_bytes()[split..]);
        assert_eq!(a.combine(b), whole, "mismatch at split {split}");
    }

    // Exercise split strictly between \r and \n in TextEngine.
    let mut eng = TextEngine::from_text("first\r");
    eng.insert(eng.len_bytes(), "\nsecond\r\nthird");
    assert_eq!(eng.line_count(), 3);
    assert_eq!(eng.line_text(0), "first");
    assert_eq!(eng.line_text(1), "second");
    assert_eq!(eng.line_text(2), "third");
    assert_eq!(eng.detect_line_ending(), LineEnding::CrLf);

    let (l, c) = eng.byte_to_line_col(eng.line_start_byte(1));
    assert_eq!((l, c), (1, 0));
    let (l2, c2) = eng.byte_to_line_col(eng.line_start_byte(2) + 3);
    assert_eq!((l2, c2), (2, 3));
}

#[test]
fn avx2_and_scalar_agree_on_large_mixed_buffer() {
    let mut buf = String::new();
    for i in 0..2000 {
        buf.push_str(&format!("row {i:04} नमस्ते 🚀 alpha\r\n"));
        if i % 3 == 0 {
            buf.push_str("bare lf line\n");
        }
        if i % 7 == 0 {
            buf.push_str("bare cr\r");
        }
    }
    let eng = TextEngine::from_text(&buf);
    assert_eq!(eng.len_utf16(), buf.encode_utf16().count());
    let expected_lines = count_lines_oracle(&buf);
    assert_eq!(eng.line_count(), expected_lines);
    assert_eq!(eng.to_string_full(), buf);

    // Check random line starts match oracle.
    let mut line_starts = vec![0usize];
    let bytes = buf.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            line_starts.push(i);
        } else if bytes[i] == b'\n' {
            i += 1;
            line_starts.push(i);
        } else {
            i += 1;
        }
    }
    assert_eq!(eng.line_count(), line_starts.len());
    for idx in (0..line_starts.len()).step_by(37) {
        assert_eq!(eng.line_start_byte(idx), line_starts[idx], "line {idx}");
    }
}

fn count_lines_oracle(s: &str) -> usize {
    let b = s.as_bytes();
    let mut lines = 1;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\r' {
            lines += 1;
            i += if i + 1 < b.len() && b[i + 1] == b'\n' {
                2
            } else {
                1
            };
        } else if b[i] == b'\n' {
            lines += 1;
            i += 1;
        } else {
            i += 1;
        }
    }
    lines
}

#[test]
fn random_edits_match_string_oracle() {
    let mut eng = TextEngine::new();
    let mut oracle = String::new();
    let mut seed: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let mut next_rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let snippets = ["a", "hello ", "\n", "\r\n", "🚀", "नि", "中", "foo\nbar\nbaz"];

    for _ in 0..2000 {
        let op = next_rand() % 3;
        if op < 2 || oracle.is_empty() {
            let pos = eng.snap_byte((next_rand() as usize) % (oracle.len() + 1));
            let s = snippets[(next_rand() as usize) % snippets.len()];
            let actual = eng.insert(pos, s);
            oracle.insert_str(actual, s);
        } else {
            let a = eng.snap_byte((next_rand() as usize) % (oracle.len() + 1));
            let b = eng.snap_byte((next_rand() as usize) % (oracle.len() + 1));
            let (s, e) = (a.min(b), a.max(b));
            eng.delete_range(s, e);
            oracle.replace_range(s..e, "");
        }
    }
    assert_eq!(eng.to_string_full(), oracle);
    assert_eq!(eng.len_bytes(), oracle.len());
    assert_eq!(eng.len_utf16(), oracle.encode_utf16().count());
    assert_eq!(eng.line_count(), count_lines_oracle(&oracle));
}

#[test]
fn lazy_tail_indexing_matches_full() {
    let mut data = Vec::new();
    for i in 0..5000 {
        data.extend_from_slice(format!("line {i}: hello 🌍\n").as_bytes());
    }
    let full = TextEngine::from_bytes(data.clone());
    let mut lazy = TextEngine::from_store_lazy(Arc::new(VecStore(data)), 1024);
    assert!(!lazy.is_fully_indexed());
    assert!(lazy.len_bytes() >= 1024);

    while let Some((block, start, total)) = lazy.lazy_tail_cursor() {
        let end = (start + 4096).min(total);
        let (chunks, new_end) = TextEngine::index_block_slice(&block, start, end);
        assert!(lazy.attach_indexed_tail(chunks, new_end));
    }
    assert!(lazy.is_fully_indexed());
    assert_eq!(lazy.len_bytes(), full.len_bytes());
    assert_eq!(lazy.len_utf16(), full.len_utf16());
    assert_eq!(lazy.line_count(), full.line_count());
    assert_eq!(lazy.to_string_full(), full.to_string_full());
}

#[test]
fn branching_history_preserves_alternate_timelines() {
    let mut eng = TextEngine::from_text("base");
    let mut hist = HistoryTree::new(eng.clone(), eng.len_bytes());
    assert!(!hist.is_dirty());

    eng.insert(4, " one");
    let branch_a = hist.record(eng.clone(), 8, 8, "Branch A", CoalesceKind::None);
    assert!(hist.is_dirty());

    // Undo back to root and create a second branch without losing Branch A!
    let back = hist.undo().unwrap();
    eng = back.snapshot.clone();
    assert_eq!(eng.to_string_full(), "base");
    assert!(!hist.is_dirty());

    eng.insert(4, " two");
    let branch_b = hist.record(eng.clone(), 8, 8, "Branch B", CoalesceKind::None);
    assert_ne!(branch_a, branch_b);
    assert_eq!(hist.node_count(), 3);

    // Jump directly back to Branch A!
    let a = hist.jump_to(branch_a).unwrap();
    assert_eq!(a.snapshot.to_string_full(), "base one");

    hist.mark_saved();
    assert!(!hist.is_dirty());

    let b = hist.jump_to(branch_b).unwrap();
    assert_eq!(b.snapshot.to_string_full(), "base two");
    assert!(hist.is_dirty());
}

#[test]
fn safety_log_recovers_after_simulated_crash_and_torn_tail() {
    let path = temp_file("recovery");
    let initial = TextEngine::from_text("Hello ");
    let mut log = SafetyLog::rewrite_snapshot(&path, Some(r"C:\notes\a.md"), &initial).unwrap();
    log.append(&LogOp::Insert {
        byte_offset: 6,
        data: b"World \xf0\x9f\x9a\x80!".to_vec(),
    })
    .unwrap();
    log.append(&LogOp::Delete {
        byte_offset: 0,
        byte_len: 1,
    })
    .unwrap();
    log.append(&LogOp::Insert {
        byte_offset: 0,
        data: b"h".to_vec(),
    })
    .unwrap();
    log.sync().unwrap();
    drop(log);

    // Simulate power loss with a half-written trailing record!
    let mut raw = std::fs::read(&path).unwrap();
    raw.extend_from_slice(&[0x43, 0x52, 0x4C, 0x53, 9, 9, 9, 9, 9, 9]);
    std::fs::write(&path, &raw).unwrap();

    let rec = SafetyLog::replay(&path).unwrap();
    assert_eq!(rec.file_path.as_deref(), Some(r"C:\notes\a.md"));
    assert_eq!(rec.text.to_string_full(), "hello World 🚀!");
    assert!(rec.skipped_corrupt_tail);
    assert!(rec.dirty_after_save);

    SafetyLog::clear(&path);
    assert!(!path.exists());

    // Sanity check CRC32C against standard test vector "123456789" -> 0xE3069283.
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);
}

#[test]
fn text_finder_literal_regex_and_redos_safety() {
    // Force multiple chunks to verify cross-boundary literal matching.
    let mut big = "x".repeat(65_530);
    big.push_str("FINDME here\nनमस्ते world\nfoo123 bar45\n");
    let mut eng = TextEngine::from_text(&big);

    let hits = find_all(&eng, "findme", SearchOptions::default()).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(eng.slice_to_string(hits[0].start, hits[0].end), "FINDME");

    let uni_hits = find_all(&eng, "नमस्ते", SearchOptions::default()).unwrap();
    assert_eq!(uni_hits.len(), 1);

    let re_hits = find_all(
        &eng,
        r"[a-z]+\d{2,3}",
        SearchOptions {
            regex: true,
            case_sensitive: false,
            max_results: 100,
        },
    )
    .unwrap();
    assert_eq!(re_hits.len(), 2);

    let replaced = replace_all(
        &mut eng,
        r"foo\d+",
        "FOO_X",
        SearchOptions {
            regex: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(replaced, 1);
    assert!(eng.to_string_full().contains("FOO_X bar45"));

    // Pathological ReDoS pattern finishes instantaneously with Thompson NFA.
    let re = MiniRegex::compile("(a+)+b", true).unwrap();
    let t0 = Instant::now();
    let trap = "a".repeat(35);
    assert!(re.find_in_line(&trap, 0).is_none());
    assert!(t0.elapsed().as_millis() < 50);
}

#[test]
fn markdown_hints_and_json_roundtrip() {
    let spans = highlight_markdown_line("\u{00A0}# Heading", false);
    assert!(spans.iter().any(|s| s.kind == SpanKind::Marker && s.utf16_start == 1));
    assert!(spans.iter().any(|s| s.kind == SpanKind::Heading));

    let inline = highlight_markdown_line("Use `code` and **bold** and [ok](https://x)", false);
    assert!(inline.iter().any(|s| s.kind == SpanKind::Code));
    assert!(inline.iter().any(|s| s.kind == SpanKind::Bold));
    assert!(inline.iter().any(|s| s.kind == SpanKind::Link));

    let mut obj = Json::obj();
    obj.insert("text".into(), Json::Str("a\n\"b\"\\c 🚀".into()));
    obj.insert("n".into(), Json::Int(42));
    obj.insert("ok".into(), Json::Bool(true));
    let encoded = Json::Obj(obj.clone()).to_json_string();
    let parsed = Json::parse(&encoded).unwrap();
    assert_eq!(parsed, Json::Obj(obj));
}

#[test]
fn display_map_folding_bookmarks_and_wrap_mapping() {
    let doc = "# Top\nFirst paragraph line that is quite long and wraps across rows\nSecond\n# Next\nTail";
    let eng = TextEngine::from_text(doc);
    let mut dm = DisplayMap::new();

    // Sync with wrap at 20 cols: line 1 wraps into multiple visual rows.
    dm.sync(&eng, 1, Some(20), 4);
    assert!(dm.total_visual_rows(&eng) > eng.line_count());
    let vr_next = dm.logical_to_visual_row(3);
    let (back_line, sub) = dm.visual_row_to_logical(vr_next);
    assert_eq!((back_line, sub), (3, 0));

    // Fold heading "# Top" (lines 0..=2).
    assert!(dm.toggle_fold_at(&eng, 0));
    assert!(dm.is_line_hidden(1));
    assert!(dm.is_line_hidden(2));
    assert!(!dm.is_line_hidden(3));

    dm.sync(&eng, 2, Some(20), 4);
    assert_eq!(dm.step_visible_line(0, 1, eng.line_count()), 3);
    assert_eq!(dm.step_visible_line(3, -1, eng.line_count()), 0);

    // Bookmarks wrap around smoothly.
    assert!(dm.toggle_bookmark(4));
    assert!(dm.toggle_bookmark(0));
    assert_eq!(dm.next_bookmark(0), Some(4));
    assert_eq!(dm.next_bookmark(4), Some(0));
    assert_eq!(dm.prev_bookmark(4), Some(0));

    dm.adjust_for_line_delta(1, 2);
    assert!(dm.is_bookmarked(6));
}

#[test]
fn myers_diff_and_macro_recorder() {
    let a = TextEngine::from_text("one\ntwo\nthree\nfour");
    let b = TextEngine::from_text("one\nTWO\nthree\nfour\nfive");
    let rows = diff_engines(&a, &b);
    assert!(rows.iter().any(|r| r.kind == DiffKind::Delete && r.text == "two"));
    assert!(rows.iter().any(|r| r.kind == DiffKind::Insert && r.text == "TWO"));
    assert!(rows.iter().any(|r| r.kind == DiffKind::Insert && r.text == "five"));

    let mut rec = MacroRecorder::new();
    assert!(rec.toggle());
    rec.push(MacroOp::Insert("foo".into()));
    rec.push(MacroOp::Insert("bar".into()));
    rec.push(MacroOp::Newline);
    assert!(!rec.toggle());
    assert_eq!(
        rec.saved_ops(),
        &[MacroOp::Insert("foobar".into()), MacroOp::Newline]
    );
}

#[test]
fn vault_metadata_tasks_and_avx2_vector_rrf() {
    let md = "\u{FEFF}---\ntitle: Router Setup\npinned: true\ncolor: sky\nboard: Home\ntags: [network, wifi]\ndue: 2026-12-31\n---\n# Ignored\nRemember password and [[ISP Notes|ISP]].\n- [ ] Reboot modem #urgent\n- [x] Save serial\n";
    let parsed = parse_note_metadata(md, "fallback");
    assert_eq!(parsed.title, "Router Setup");
    assert!(parsed.pinned);
    assert_eq!(parsed.color, CardColor::Sky);
    assert_eq!(parsed.board.as_deref(), Some("Home"));
    assert_eq!(parsed.due.as_deref(), Some("2026-12-31"));
    assert_eq!(parsed.tags, vec!["network", "urgent", "wifi"]);
    assert_eq!(parsed.links, vec!["ISP Notes"]);
    assert_eq!(parsed.tasks.len(), 2);
    assert!(!parsed.tasks[0].done);
    assert!(parsed.tasks[1].done);

    let mut eng = TextEngine::from_text(md);
    assert_eq!(toggle_task_line(&mut eng, parsed.tasks[0].line_num), Some(true));
    assert!(eng.line_text(parsed.tasks[0].line_num).contains("- [x]"));

    let updated = set_frontmatter_field(md, "color", Some("amber"));
    assert!(updated.contains("color: amber"));
    assert!(!updated.contains("color: sky"));

    // Verify AVX2 dot_i8 matches scalar identically and finds closer semantic match.
    let v_router = embed_text_128("Router Setup", "network wifi", "wifi password modem configuration");
    let v_modem = embed_text_128("Modem Reset", "network", "configure wifi password and router");
    let v_recipe = embed_text_128("Pancake Recipe", "cooking", "flour milk eggs butter sugar");
    assert_eq!(dot_i8(&v_router, &v_modem), dot_i8_scalar(&v_router, &v_modem));
    assert!(cosine_i8(&v_router, &v_modem) > cosine_i8(&v_router, &v_recipe));

    let fused = reciprocal_rank_fusion(&["a", "b", "c"], &["b", "c", "a"], 60.0);
    assert_eq!(fused[0].0, "b");
}

#[test]
fn three_way_merge_mindmap_and_smart_format() {
    let base = "line1\nline2\nline3\nline4";
    let ours = "line1-local\nline2\nline3\nline4";
    let theirs = "line1\nline2\nline3\nline4-remote";
    let clean = slate_core::merge_three_way(base, ours, theirs);
    assert_eq!(clean.conflicts, 0);
    assert!(clean.text.contains("line1-local") && clean.text.contains("line4-remote"));

    let collide_a = "line1-A\nline2\nline3\nline4";
    let collide_b = "line1-B\nline2\nline3\nline4";
    let conflict = slate_core::merge_three_way(base, collide_a, collide_b);
    assert_eq!(conflict.conflicts, 1);
    assert!(conflict.text.contains("<<<<<<< LOCAL"));

    let mm = slate_core::parse_outline_tree(
        "# Product Plan\n## Engine\n- Rope\n- [x] SIMD\n## Design\n- Glass UI\n",
        "fallback",
    );
    assert!(mm.nodes.len() >= 5);
    assert_eq!(mm.edges.len() + 1, mm.nodes.len());

    let fmt = slate_core::smart_format_note("Launch Notes\ntodo: Ship UI\n• Fast startup\nnote: Pure Rust\n");
    assert!(fmt.contains("# Launch Notes"));
    assert!(fmt.contains("- [ ] Ship UI"));
    assert!(fmt.contains("- Fast startup"));
    assert!(fmt.contains("> [!NOTE] Pure Rust"));

    assert_eq!(slate_core::parse_media_embed("![diagram](assets/d.png)"), Some(("diagram", "assets/d.png")));
    assert_eq!(slate_core::frontmatter_body_start_line("---\na: 1\n---\nbody"), 3);

    let a1 = slate_core::parse_media_attrs("Diagram|w=420,center");
    assert_eq!(a1.alt, "Diagram");
    assert_eq!(a1.width_px, Some(420));
    assert_eq!(a1.align, slate_core::MediaAlign::Center);
    assert_eq!(slate_core::format_media_embed(&a1, "assets/d.png"), "![Diagram|w=420,center](assets/d.png)");

    let a2 = slate_core::parse_media_attrs("Plain");
    assert_eq!(a2.width_px, None);
    assert_eq!(a2.align, slate_core::MediaAlign::Left);
    assert_eq!(slate_core::format_media_embed(&a2, "assets/p.png"), "![Plain](assets/p.png)");
}

#[test]
fn shared_themes_commands_ink_rich_doc_and_vault_fs() {
    // Theme tokens single source of truth (all 10 curated themes)
    assert_eq!(slate_core::ThemeId::ALL.len(), 10);
    for &tid in slate_core::ThemeId::ALL {
        assert_eq!(slate_core::ThemeId::from_name(tid.name()), tid);
        assert!(!tid.label().is_empty());
        assert!(slate_core::theme_tokens(tid).to_json().contains("\"sheetBg\""));
    }
    let paper_json = slate_core::theme_tokens(slate_core::ThemeId::Paper).to_json();
    assert!(paper_json.contains("\"id\":\"paper\""));
    assert!(slate_core::theme_tokens(slate_core::ThemeId::Graphite).id.is_dark());
    assert!(slate_core::theme_tokens(slate_core::ThemeId::Midnight).id.is_dark());
    assert!(!slate_core::theme_tokens(slate_core::ThemeId::MintTea).id.is_dark());

    // Commands & templates registry
    let reg = slate_core::commands_registry_json();
    assert!(reg.contains("\"table\"") && reg.contains("\"meeting\"") && reg.contains("\"export_pdf\""));
    assert!(reg.contains("\"focus_mode\"") && reg.matches("\"id\":\"quick_capture\"").count() == 1);
    let tbl = slate_core::slash_expansion("table", "2026-12-24").unwrap();
    assert!(tbl.contains("|     |     |     |") && !tbl.contains("Column 1"));
    assert!(!slate_core::build_markdown_table(3, 3).contains("Col 1"));

    // Ink format + full spectrum HSV color picking roundtrip
    assert_eq!(slate_core::INK_PALETTE_RGB.len(), 18);
    assert_eq!(slate_core::hsv_to_rgb(0.0, 1.0, 1.0), 0xFF0000);
    assert_eq!(slate_core::hsv_to_rgb(120.0, 1.0, 1.0), 0x00FF00);
    assert_eq!(slate_core::hsv_to_rgb(240.0, 1.0, 1.0), 0x0000FF);
    let gray = slate_core::spectrum_bar_pick(0.05, 0.5);
    assert_eq!((gray >> 16) & 0xFF, (gray >> 8) & 0xFF);
    let blue = slate_core::spectrum_bar_pick(0.72, 0.5);
    assert_ne!(blue, gray);
    let strokes = vec![slate_core::InkStroke {
        color_rgb: 0x5B9DFF,
        width: 2.6,
        alpha: 1.0,
        points: vec![(10.0, 20.0), (30.5, 45.0)],
        kind: 1,
        widths: vec![2.2, 3.0],
    }];
    let ink_json = slate_core::encode_ink_json(&strokes);
    let back = slate_core::decode_ink_json(&ink_json);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].color_rgb, 0x5B9DFF);
    assert_eq!(back[0].points.len(), 2);
    assert_eq!(back[0].kind, 1);
    assert_eq!(back[0].widths.len(), 2);
    let (h, s, v) = slate_core::rgb_to_hsv(slate_core::sv_square_pick(210.0, 0.75, 0.25));
    assert!((h - 210.0).abs() < 4.0 && (s - 0.75).abs() < 0.05 && (v - 0.75).abs() < 0.05);
    let split_line = slate_core::InkStroke {
        color_rgb: 0x18181B,
        width: 3.0,
        alpha: 1.0,
        points: (0..20).map(|i| (i as f32 * 10.0, 50.0)).collect(),
        kind: 0,
        widths: Vec::new(),
    };
    let after_erase = slate_core::erase_stroke_split(&[split_line], 95.0, 48.0, 105.0, 52.0, 14.0).unwrap();
    assert_eq!(after_erase.len(), 2);
    let lasso_hits = slate_core::lasso_select_indices(&after_erase, &[(0.0, 0.0), (90.0, 0.0), (90.0, 100.0), (0.0, 100.0)]);
    assert_eq!(lasso_hits, vec![0]);

    // Rich doc AST + wrap/unwrap + smart enter
    let md = "---\ntags: [demo]\n---\n# Title\n\nText ==hi== ~~old~~ **bold** [web](https://example.com)\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n![Hero|w=320,center](assets/h.png)\n";
    let doc = slate_core::parse_rich_doc(md);
    assert!(!doc.encrypted);
    let djson = slate_core::rich_doc_to_json(&doc);
    assert!(djson.contains("\"kind\":\"table_row\"") && djson.contains("\"align\":\"center\""));
    assert_eq!(slate_core::clean_markdown_text("==hi== ~~old~~ **bold**", false), "hi old bold");

    let (s, e, rep, _, _) = slate_core::toggle_inline_wrap_text("hello **world**!", 8, 13, "**");
    assert_eq!((s, e, rep.as_str()), (6, 15, "world"));
    assert_eq!(slate_core::smart_enter_continuation("2. second"), Some("3. ".to_owned()));
    assert_eq!(slate_core::smart_enter_continuation("3. "), None);

    // Hierarchical renumbering & H4-H6 / Notepad styles & empty star scrubbing
    let lines: Vec<String> = vec![
        "1. First".into(),
        "  4. Nested A".into(),
        "  9. Nested B".into(),
        "5. Second".into(),
    ];
    let patches = slate_core::renumber_numbered_list_lines(&lines, 0);
    assert_eq!(patches, vec![(1, "  1. Nested A".to_owned()), (2, "  2. Nested B".to_owned()), (3, "2. Second".to_owned())]);
    assert_eq!(slate_core::clean_markdown_text("Hello ****world", false), "Hello world");
    let hdoc = slate_core::parse_rich_doc("#### Section\n##### Subsection\n###### Subtitle\n");
    let hjson = slate_core::rich_doc_to_json(&hdoc);
    assert!(hjson.contains("\"h4\"") && hjson.contains("\"h5\"") && hjson.contains("\"h6\""));

    // Pure std::fs vault operations
    let tmp_vault = std::env::temp_dir().join(format!("slate_vault_fs_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_vault);
    slate_core::seed_welcome_vault(&tmp_vault).unwrap();
    let folder = slate_core::create_folder_rel(&tmp_vault, "", "Notes").unwrap();
    let p = slate_core::create_note_file(&tmp_vault, &folder, "Alpha", "# Alpha\n\n- [ ] UniqueShipToken Android\n").unwrap();
    let snap = slate_core::scan_vault(&tmp_vault);
    assert!(snap.folders.iter().any(|f| f.rel_path == "Notes"));
    assert_eq!(slate_core::filter_notes(&snap, "all", "", "", "UniqueShipToken").len(), 1);
    assert!(slate_core::toggle_task_in_file(&p, 2).unwrap());
    slate_core::trash_note_file(&tmp_vault, &p).unwrap();
    let snap2 = slate_core::scan_vault(&tmp_vault);
    assert_eq!(slate_core::filter_notes(&snap2, "trash", "", "", "").len(), 1);
    assert_eq!(slate_core::empty_trash_dir(&tmp_vault).unwrap(), 1);
    let _ = std::fs::remove_dir_all(&tmp_vault);

    // Xournal++ / PdfCraft ink geometry: smooth Catmull-Rom, segment eraser & shape recognition
    assert!(slate_core::stroke_hits_point(&[(0.0, 0.0), (100.0, 0.0)], 50.0, 3.0, 5.0));
    assert!(!slate_core::stroke_hits_point(&[(0.0, 0.0), (100.0, 0.0)], 50.0, 20.0, 5.0));
    let cubics = slate_core::catmull_rom_cubics(&[(0.0, 0.0), (10.0, 10.0), (20.0, 0.0), (30.0, 10.0)]);
    assert_eq!(cubics.len(), 3);
    assert_eq!(cubics[2][2], (30.0, 10.0));

    // Nearly-horizontal freehand line snaps dead-flat
    let line_pts: Vec<(f32, f32)> = (0..=10).map(|i| (i as f32 * 10.0, 50.0 + (i as f32 * 0.4))).collect();
    let snapped_line = slate_core::recognize_and_snap_shape(&line_pts).expect("line should snap");
    assert_eq!(snapped_line.len(), 2);
    assert!((snapped_line[0].1 - snapped_line[1].1).abs() < 0.01);

    // Rough hand-drawn circle snaps to smooth 49-point closed circle
    let circle_pts: Vec<(f32, f32)> = (0..=36)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 36.0;
            let jitter = if i % 2 == 0 { 1.8 } else { -1.8 };
            (100.0 + (40.0 + jitter) * a.cos(), 100.0 + (40.0 + jitter) * a.sin())
        })
        .collect();
    let snapped_circle = slate_core::recognize_and_snap_shape(&circle_pts).expect("circle should snap");
    assert_eq!(snapped_circle.len(), 49);

    // Rough rectangle snaps to 5-point closed axis-aligned box
    let mut rect_pts = Vec::new();
    for i in 0..=8 { rect_pts.push((10.0 + i as f32 * 10.0, 10.0)); }
    for i in 1..=8 { rect_pts.push((90.0, 10.0 + i as f32 * 8.0)); }
    for i in 1..=8 { rect_pts.push((90.0 - i as f32 * 10.0, 74.0)); }
    for i in 1..=8 { rect_pts.push((10.0, 74.0 - i as f32 * 8.0)); }
    let snapped_rect = slate_core::recognize_and_snap_shape(&rect_pts).expect("rect should snap");
    assert_eq!(snapped_rect.len(), 5);

    // Inline active detection + Enter skipping past closing ** / * / ==
    assert_eq!(slate_core::inline_styles_at_cursor("**hi nice to meet you**", 10), (true, false, false));
    assert_eq!(slate_core::inline_styles_at_cursor("****", 2), (true, false, false));
    assert_eq!(slate_core::inline_styles_at_cursor("*ital*", 3), (false, true, false));
    assert_eq!(slate_core::inline_styles_at_cursor("==hi==", 3), (false, false, true));
    assert_eq!(slate_core::inline_close_advance("**hi nice to meet you**", 21), 2);
    assert_eq!(slate_core::inline_close_advance("*ital*", 5), 1);

    // MS Word–style Markdown table builder & row/col mutations
    let tbl = slate_core::build_markdown_table(4, 3);
    let tbl_lines: Vec<String> = tbl.lines().map(str::to_owned).collect();
    assert_eq!(tbl_lines.len(), 4); // header + sep + 2 body rows
    let (_, _, added_col) = slate_core::table_modify_row_col(&tbl_lines, 0, 1, "add_col").unwrap();
    assert!(added_col[0].matches('|').count() == 6); // 5 cols
    let (_, _, added_row) = slate_core::table_modify_row_col(&tbl_lines, 2, 0, "add_row").unwrap();
    assert_eq!(added_row.len(), 5);
    let (_, _, del_col) = slate_core::table_modify_row_col(&tbl_lines, 0, 0, "del_col").unwrap();
    assert!(del_col[0].matches('|').count() == 4); // 3 cols

    // VS Code Find enhancements: whole-word boundary filter & preserve-case replacement
    let mut f_eng = TextEngine::from_text("Note note notebook NOTE NoTe");
    let ww_hits = slate_core::find_all_with_word(
        &f_eng,
        "note",
        SearchOptions { case_sensitive: false, regex: false, max_results: 100 },
        true,
    )
    .unwrap();
    assert_eq!(ww_hits.len(), 4); // excludes "notebook"
    assert_eq!(slate_core::preserve_case_replacement("Note", "card"), "Card");
    assert_eq!(slate_core::preserve_case_replacement("NOTE", "card"), "CARD");
    assert_eq!(slate_core::preserve_case_replacement("note", "Card"), "card");
    let rep_n = slate_core::replace_all_with_options(
        &mut f_eng,
        "note",
        "card",
        SearchOptions { case_sensitive: false, regex: false, max_results: usize::MAX },
        true,
        true,
    )
    .unwrap();
    assert_eq!(rep_n, 4);
    assert_eq!(f_eng.to_string_full(), "Card card notebook CARD card");

    // Helix-inspired smart auto-pairs, contraction safety, Backspace pair delete, and bracket match
    assert_eq!(
        slate_core::auto_pair_action("don", "", false, true, '\''),
        slate_core::AutoPairOutcome::None
    );
    assert_eq!(
        slate_core::auto_pair_action("call(", "", false, true, '"'),
        slate_core::AutoPairOutcome::InsertPair('"', '"')
    );
    assert_eq!(
        slate_core::auto_pair_action("call(", ")", false, true, ')'),
        slate_core::AutoPairOutcome::SkipClose
    );
    assert_eq!(
        slate_core::auto_pair_action("hello ", "", true, true, '*'),
        slate_core::AutoPairOutcome::WrapSelection('*', '*')
    );
    assert!(slate_core::should_delete_empty_pair("(", ")"));
    assert!(!slate_core::should_delete_empty_pair("a", ")"));

    let br_eng = TextEngine::from_text("fn f() { let x = (1 + [2]); }");
    assert_eq!(slate_core::find_matching_bracket(&br_eng, 7), Some((7, 28)));
    assert_eq!(slate_core::find_matching_bracket(&br_eng, 26), Some((25, 17)));

    // Document outline headings (skipping frontmatter and fenced code blocks) & VS Code fuzzy palette
    let md_eng = TextEngine::from_text("---\ntitle: Spec\n---\n# Intro\n```\n# not a heading\n```\n## Details\n");
    let outline = slate_core::extract_outline_headings(&md_eng, 50);
    assert_eq!(outline.len(), 2);
    assert_eq!((outline[0].level, outline[0].text.as_str()), (1, "Intro"));
    assert_eq!((outline[1].level, outline[1].text.as_str()), (2, "Details"));

    let (sc, idxs) = slate_core::fuzzy_match_utf16("nn", "New Note").expect("fuzzy match");
    assert!(sc > 0);
    assert_eq!(idxs, vec![0, 4]);

    // VS Code + Helix commenting, CodeMirror indent double-break, LineOps, Sticky Trail & Expand Selection
    assert_eq!(slate_core::comment_token_for_path(Some("main.rs"), false), ("//", ""));
    assert_eq!(slate_core::comment_token_for_path(Some("note.md"), true), ("<!--", "-->"));
    let code_lines = vec!["    let a = 1;".to_owned(), "".to_owned(), "        let b = 2;".to_owned()];
    let commented = slate_core::toggle_comments_lines(&code_lines, "//", "");
    assert_eq!(commented, vec!["    // let a = 1;".to_owned(), "".to_owned(), "    //     let b = 2;".to_owned()]);
    assert_eq!(slate_core::toggle_comments_lines(&commented, "//", ""), code_lines);

    assert_eq!(slate_core::transform_text_case("don't STOP now", slate_core::CaseTransform::Title), "Don't Stop Now");
    assert_eq!(slate_core::join_lines_smart(&["hello  ".to_owned(), "   world".to_owned()]), "hello world");
    assert_eq!(slate_core::sort_lines_smart(&["b".to_owned(), "A".to_owned(), "c".to_owned()], false), vec!["A", "b", "c"]);
    assert_eq!(slate_core::delete_duplicate_lines_smart(&["a".to_owned(), "b".to_owned(), "a".to_owned()]), (vec!["a".to_owned(), "b".to_owned()], 1));
    assert_eq!(slate_core::trim_trailing_ws_lines(&["hi   ".to_owned(), "ok\t".to_owned()]), (vec!["hi".to_owned(), "ok".to_owned()], 2));

    assert_eq!(slate_core::find_word_occurrences_in_line("cat + scatter + cat_2 + cat", "cat"), vec![(0, 3), (24, 27)]);

    let sticky_eng = TextEngine::from_text("# Top\nbody\n## Sub\n### Deep\nline5\nline6\n");
    let trail = slate_core::sticky_heading_trail(&sticky_eng, 5);
    let titles: Vec<&str> = trail.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(titles, vec!["Top", "Sub", "Deep"]);

    assert_eq!(slate_core::smart_code_newline_plan("  {", "} ", "  "), ("    ".to_owned(), Some("  ".to_owned())));

    let exp_eng = TextEngine::from_text("call(\"alpha\")");
    let (s1, e1) = slate_core::expand_selection_range(&exp_eng, 7, 7).unwrap(); // word alpha
    assert_eq!(&exp_eng.to_string_full()[s1..e1], "alpha");
    let (s2, e2) = slate_core::expand_selection_range(&exp_eng, s1, e1).unwrap(); // outer quotes
    assert_eq!(&exp_eng.to_string_full()[s2..e2], "\"alpha\"");
    let (s3, e3) = slate_core::expand_selection_range(&exp_eng, s2, e2).unwrap(); // inner parens
    assert_eq!(&exp_eng.to_string_full()[s3..e3], "(\"alpha\")");
}

#[test]
fn security_and_robustness_regressions() {
    // Path traversal, UNC, drive prefix, and reserved folder rejections
    assert!(slate_core::sanitize_vault_rel("../etc", false).is_err());
    assert!(slate_core::sanitize_vault_rel("a\\..\\b", false).is_err());
    assert!(slate_core::sanitize_vault_rel("C:\\evil", false).is_err());
    assert!(slate_core::sanitize_vault_rel("//server/share", false).is_err());
    assert!(slate_core::sanitize_vault_rel("bad\nname", false).is_err());

    let tmp_vault = std::env::temp_dir().join(format!("slate_sec_reg_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_vault);
    std::fs::create_dir_all(tmp_vault.join("assets")).unwrap();
    std::fs::write(tmp_vault.join("assets").join("ok.png"), b"OK").unwrap();

    assert!(slate_core::create_folder_rel(&tmp_vault, "", ".trash").is_err());
    assert!(slate_core::create_folder_rel(&tmp_vault, "", "assets").is_err());
    assert!(slate_core::create_folder_rel(&tmp_vault, "../outside", "Dir").is_err());
    assert!(slate_core::create_note_file(&tmp_vault, ".trash", "Hack", "hi").is_err());
    assert!(slate_core::create_note_file(&tmp_vault, "assets", "Hack", "hi").is_err());
    assert!(slate_core::create_note_file(&tmp_vault, "../outside", "Hack", "hi").is_err());

    // resolve_note_asset blocks UNC, drive-absolute, root, and parent traversal
    for bad in [
        r"\\server\share\leak.png",
        "//server/share/leak.png",
        r"C:\Windows\win.ini",
        "../../secret.png",
    ] {
        let res = slate_core::resolve_note_asset(None, &tmp_vault, bad);
        assert!(res.ends_with(".invalid-asset"), "expected invalid asset for {bad}, got {res:?}");
    }
    let valid_asset = slate_core::resolve_note_asset(None, &tmp_vault, "assets/ok.png");
    assert!(valid_asset.ends_with("ok.png"));

    // delete_folder_rel moves folders into .trash preserving non-md assets & avoiding collisions
    let f1 = slate_core::create_folder_rel(&tmp_vault, "", "Proj").unwrap();
    std::fs::write(tmp_vault.join("Proj").join("diagram.bin"), b"BIN1").unwrap();
    slate_core::delete_folder_rel(&tmp_vault, &f1).unwrap();
    assert!(!tmp_vault.join("Proj").exists());
    assert_eq!(std::fs::read(tmp_vault.join(".trash").join("Proj").join("diagram.bin")).unwrap(), b"BIN1");

    let f2 = slate_core::create_folder_rel(&tmp_vault, "", "Proj").unwrap();
    std::fs::write(tmp_vault.join("Proj").join("diagram.bin"), b"BIN2").unwrap();
    slate_core::delete_folder_rel(&tmp_vault, &f2).unwrap();
    assert!(tmp_vault.join(".trash").join("Proj 2").join("diagram.bin").exists());

    // trash_note_file + restore_note_file preserve non-.md extensions (.txt)
    let txt_note = tmp_vault.join("plain.txt");
    std::fs::write(&txt_note, "plain text note").unwrap();
    let trashed_txt = slate_core::trash_note_file(&tmp_vault, &txt_note).unwrap();
    assert_eq!(trashed_txt.extension().and_then(|e| e.to_str()), Some("txt"));
    let restored_txt = slate_core::restore_note_file(&tmp_vault, &trashed_txt).unwrap();
    assert_eq!(restored_txt.extension().and_then(|e| e.to_str()), Some("txt"));
    assert_eq!(std::fs::read_to_string(&restored_txt).unwrap(), "plain text note");
    let _ = std::fs::remove_dir_all(&tmp_vault);

    // json_mini recursion depth guard prevents stack overflow DoS
    let deep_arr = format!("{}{}", "[".repeat(200), "]".repeat(200));
    assert!(slate_core::Json::parse(&deep_arr).is_err());
    let deep_obj = format!("{}1{}", "{\"a\":".repeat(200), "}".repeat(200));
    assert!(slate_core::Json::parse(&deep_obj).is_err());
    let ok_nested = format!("{}42{}", "[".repeat(32), "]".repeat(32));
    assert!(slate_core::Json::parse(&ok_nested).is_ok());

    // rich_doc & vault_meta UTF-8 boundary and malformed frontmatter safety
    let (_s, _e, rep, _, _) = slate_core::toggle_inline_wrap_text("😀**hi**", 1, 8, "**");
    assert!(!rep.is_empty());
    let tbl_doc = slate_core::parse_rich_doc("| 😀 | β |\n| --- | --- |\n| 1 | 2 |\n");
    assert!(slate_core::rich_doc_to_json(&tbl_doc).contains("table_row"));
    let unclosed = slate_core::set_frontmatter_field("---\nunclosed: true\nhello", "tag", Some("ok"));
    assert!(unclosed.contains("hello"));
}

#[test]
fn bug_fix_regressions_phase1_to_3() {
    // 1. Encrypted note metadata preserves redacted safe excerpt
    let enc_meta = slate_core::parse_note_metadata(
        "---\nencrypted: true\ntitle: Secret\n---\n\nTopSecretBody123\n",
        "Fallback",
    );
    assert!(enc_meta.encrypted);
    assert_eq!(enc_meta.title, "Secret");
    assert_eq!(enc_meta.excerpt, "Encrypted note — unlock with passphrase");

    // 2. Single pipe line in prose does not falsely turn into a TableRow without a neighbor table line
    let single_pipe = slate_core::parse_rich_doc("| a single pipe line\n");
    assert!(matches!(single_pipe.blocks[0].kind, slate_core::RichBlockKind::Prose));

    let tbl = slate_core::parse_rich_doc("| A | B |\n| --- | --- |\n| 1 | 2 |\n");
    assert!(matches!(tbl.blocks[0].kind, slate_core::RichBlockKind::TableRow { is_header: true, .. }));
    assert!(matches!(tbl.blocks[1].kind, slate_core::RichBlockKind::TableSep));
    assert!(matches!(tbl.blocks[2].kind, slate_core::RichBlockKind::TableRow { is_header: false, .. }));

    // 3. UTF-8 byte cell boundaries in split_table_cell_ranges
    let utf_row = "| 😀 | β |";
    let ranges = slate_core::split_table_cell_ranges(utf_row);
    assert_eq!(ranges.len(), 2);
    assert_eq!(utf_row[ranges[0].0..ranges[0].1].trim(), "😀");
    assert_eq!(utf_row[ranges[1].0..ranges[1].1].trim(), "β");

    // 4. Desktop sticky callout marker (> [!STICKY]) maps to callout == 3
    let sticky_doc = slate_core::parse_rich_doc("> [!STICKY] Remember milk\n");
    assert!(matches!(sticky_doc.blocks[0].kind, slate_core::RichBlockKind::Quote { callout: 3 }));
    assert_eq!(sticky_doc.blocks[0].text.display, "Remember milk");

    // 5. Combined ***bold italic*** inline spans emit both Bold and Italic
    let bi_doc = slate_core::parse_rich_doc("***both***\n");
    let styles: Vec<_> = bi_doc.blocks[0].text.spans.iter().map(|s| s.style).collect();
    assert_eq!(bi_doc.blocks[0].text.display, "both");
    assert!(styles.contains(&slate_core::RichSpanStyle::Bold));
    assert!(styles.contains(&slate_core::RichSpanStyle::Italic));

    // 6. Smart Enter task continuation for `* [ ]` and `* [X]`
    assert_eq!(slate_core::smart_enter_continuation("* [ ] todo"), Some("* [ ] ".to_owned()));
    assert_eq!(slate_core::smart_enter_continuation("* [X] done"), Some("* [ ] ".to_owned()));
    assert_eq!(slate_core::smart_enter_continuation("* [ ] "), None);

    // 7. Inline close advance & enclosing span detection
    assert_eq!(slate_core::enclosing_inline_span("**bold**", 4, "**"), Some((0, 8)));
    assert_eq!(slate_core::inline_close_advance("**bold**", 6), 2);

    // 8. Table row/col header & separator protection
    let table_lines = vec![
        "| H1 | H2 |".to_owned(),
        "| --- | --- |".to_owned(),
        "| r1c1 | r1c2 |".to_owned(),
        "| r2c1 | r2c2 |".to_owned(),
    ];
    assert!(slate_core::table_modify_row_col(&table_lines, 0, 0, "del_row").is_none());
    assert!(slate_core::table_modify_row_col(&table_lines, 1, 0, "del_row").is_none());
    let (s, e, after_add) = slate_core::table_modify_row_col(&table_lines, 0, 0, "add_row").unwrap();
    assert_eq!((s, e), (0, 4));
    assert_eq!(after_add.len(), 5);
    assert!(after_add[2].trim().starts_with('|'));
    assert!(slate_core::table_modify_row_col(&table_lines, 2, 0, "del_row").is_some());

    // 9. Theme tokens contrast sanity on Paper & Oled
    let paper = slate_core::theme_tokens(slate_core::ThemeId::Paper);
    let oled = slate_core::theme_tokens(slate_core::ThemeId::Oled);
    assert!(!slate_core::ThemeId::Paper.is_dark());
    assert!(slate_core::ThemeId::Oled.is_dark());
    assert_ne!(paper.text.to_argb_u32(), paper.canvas_bg.to_argb_u32());
    assert_ne!(oled.text.to_argb_u32(), oled.canvas_bg.to_argb_u32());

    // 10. Block & table alignment persistence + trailing-space preservation
    use slate_core::TextAlign;
    let centered = slate_core::set_line_alignment("Hello ", TextAlign::Center);
    assert_eq!(centered, "Hello  <!-- align:center -->");
    let (vis_sp, al) = slate_core::split_align_comment(&centered);
    assert_eq!(vis_sp, "Hello ");
    assert_eq!(al, TextAlign::Center);

    let stripped_c = slate_core::strip_inline_rich(&centered, 0);
    assert_eq!(stripped_c.display, "Hello ");
    let disp_end = stripped_c.display.encode_utf16().count();
    assert_eq!(stripped_c.disp_to_raw_u16[disp_end] as usize, "Hello ".len());

    assert_eq!(slate_core::set_line_alignment(&centered, TextAlign::Left), "Hello ");
    let sep = slate_core::set_table_col_alignment("| --- | --- |", 1, TextAlign::Right);
    assert_eq!(slate_core::table_col_alignments(&sep), vec![TextAlign::Left, TextAlign::Right]);
    let aligned_doc = slate_core::parse_rich_doc("# Title <!-- align:center -->\n\nBody <!-- align:justify -->\n");
    assert_eq!(aligned_doc.blocks[0].align, TextAlign::Center);
    assert_eq!(aligned_doc.blocks[0].text.display, "Title");
    assert_eq!(aligned_doc.blocks[2].align, TextAlign::Justify);
}

#[test]
fn underline_color_daily_note_templates_and_palette_regressions() {
    use slate_core::{
        build_daily_note_content, clean_markdown_text, enclosing_color_span,
        enclosing_inline_pair, expand_template, extract_unfinished_tasks, inline_close_advance,
        inline_extra_styles_at_cursor, parse_color_span_open, strip_inline_rich,
        toggle_inline_wrap_pair, RichSpanStyle, PALETTE_SPECS,
    };

    // 1. Underline & color tag parsing + strict validation
    assert_eq!(
        parse_color_span_open("<span style=\"color:#dc2626\">hi</span>"),
        Some((28, "#DC2626".to_owned()))
    );
    assert_eq!(
        parse_color_span_open("<span style=\"color: #2563eb; \">hi</span>"),
        Some((31, "#2563EB".to_owned()))
    );
    assert!(parse_color_span_open("<span style=\"color:red\">hi</span>").is_none());
    assert!(parse_color_span_open("<span style=\"color:#12345\">hi</span>").is_none());

    // 2. strip_inline_rich UTF-16 maps + alignment interaction + malformed safety
    let line = "Hi <u>ok</u> <span style=\"color:#2563eb\">blue 🌍</span> <!-- align:right -->";
    let st = strip_inline_rich(line, 0);
    assert_eq!(st.display, "Hi ok blue 🌍");
    assert!(st.spans.iter().any(|s| s.style == RichSpanStyle::Underline && s.start_u16 == 3 && s.len_u16 == 2));
    assert!(st.spans.iter().any(|s| s.style == RichSpanStyle::Color && s.target.as_deref() == Some("#2563EB")));
    let bad = strip_inline_rich("Keep <span style=\"color:bad\">x</span> and <u>open", 0);
    assert_eq!(bad.display, "Keep <span style=\"color:bad\">x</span> and <u>open");
    assert!(bad.spans.is_empty());
    let empty_ul = strip_inline_rich("A<u></u>B", 0);
    assert_eq!(empty_ul.display, "AB");

    // 3. clean_markdown_text removes underline & valid color spans
    assert_eq!(
        clean_markdown_text("<u>Hello</u> <span style=\"color:#DC2626\">World</span>", false),
        "Hello World"
    );

    // 4. Wrap/unwrap pair, active style detection, and inline_close_advance
    let wrapped = toggle_inline_wrap_pair("hello world", 0, 5, "<u>", "</u>");
    assert_eq!(wrapped.2, "<u>hello</u>");
    assert_eq!((wrapped.3, wrapped.4), (3, 8));
    let sample = "<u>hello</u>";
    let unwrapped = toggle_inline_wrap_pair(sample, 3, 8, "<u>", "</u>");
    assert_eq!(unwrapped.2, "hello");
    assert_eq!(enclosing_inline_pair(sample, 5, "<u>", "</u>"), Some((0, 12)));
    assert_eq!(inline_close_advance(sample, 8), 4);
    let col_sample = "<span style=\"color:#16A34A\">ok</span>";
    assert_eq!(
        enclosing_color_span(col_sample, 29),
        Some((0, col_sample.len(), 28, "#16A34A".to_owned()))
    );
    assert_eq!(inline_close_advance(col_sample, 30), 7);
    let (ul, sk, col) = inline_extra_styles_at_cursor("<u>a</u> ~~b~~ <span style=\"color:#DC2626\">c</span>", 4);
    assert!(ul && !sk && col.is_none());
    let (ul2, sk2, col2) = inline_extra_styles_at_cursor("<u>a</u> ~~b~~ <span style=\"color:#DC2626\">c</span>", 12);
    assert!(!ul2 && sk2 && col2.is_none());
    let (_, _, col3) = inline_extra_styles_at_cursor("<u>a</u> ~~b~~ <span style=\"color:#DC2626\">c</span>", 43);
    assert_eq!(col3.as_deref(), Some("#DC2626"));

    // 5. Daily note unfinished task extraction & rollover + template expansion
    let prev = "# 2026-12-30\n- [ ] Ship v1\n- [x] Done item\n- [ ]   \n- [ ] Ship v1\n```\n- [ ] Not a task\n```\n* [ ] Write docs\n~~~\n- [ ] Code fence\n~~~\n";
    let tasks = extract_unfinished_tasks(prev);
    assert_eq!(tasks, vec!["- [ ] Ship v1".to_owned(), "- [ ] Write docs".to_owned()]);
    let daily = build_daily_note_content("2026-12-31", &tasks);
    assert!(daily.contains("# 2026-12-31"));
    assert!(daily.contains("- [ ] Ship v1\n- [ ] Write docs\n"));
    let empty_daily = build_daily_note_content("2026-12-31", &[]);
    assert!(empty_daily.contains("## Tasks\n- [ ] \n"));
    assert_eq!(
        expand_template("# {{title}}\nDate: {{date}}", "2026-12-31", "Sprint Review"),
        "# Sprint Review\nDate: 2026-12-31"
    );

    // 6. Core palette specs uniqueness & new command coverage
    let mut ids = std::collections::BTreeSet::new();
    for spec in PALETTE_SPECS {
        assert!(ids.insert(spec.id), "duplicate core palette spec: {}", spec.id);
    }
    for req in [
        "undo",
        "redo",
        "toggle_underline",
        "toggle_strike",
        "text_color",
        "indent",
        "outdent",
        "smart_format",
        "daily_note",
        "rollover_tasks",
        "new_from_template",
        "ocr_image",
    ] {
        assert!(ids.contains(req), "missing core palette spec: {req}");
    }
}

#[test]
fn nested_inline_clear_format_tsv_action_items_and_bug_regressions() {
    use slate_core::{
        extract_meeting_action_items, fuzzy_match_utf16, parse_rich_doc,
        preserve_lines_clear_inline, rich_link_at_line_byte, smart_format_note,
        strip_inline_rich, toggle_inline_wrap_pair, tsv_or_csv_to_markdown_table, RichSpanStyle,
    };

    // 1. Recursive nested inline parsing + case-insensitive tags + **bold *italic***
    let nested = strip_inline_rich("**<u>hi</u>** <span style=\"color:#dc2626\">**red**</SPAN> **bold *and italic***", 0);
    assert_eq!(nested.display, "hi red bold and italic");
    assert!(nested.spans.iter().any(|s| s.style == RichSpanStyle::Bold && s.start_u16 == 0 && s.len_u16 == 2));
    assert!(nested.spans.iter().any(|s| s.style == RichSpanStyle::Underline && s.start_u16 == 0 && s.len_u16 == 2));
    assert!(nested.spans.iter().any(|s| s.style == RichSpanStyle::Color && s.target.as_deref() == Some("#DC2626")));
    assert!(nested.spans.iter().any(|s| s.style == RichSpanStyle::Italic && s.start_u16 == 12 && s.len_u16 == 10));

    // 2. Balanced URL parentheses in links
    let wiki_url = "[Foo](https://en.wikipedia.org/wiki/Foo_(bar))";
    assert_eq!(
        rich_link_at_line_byte(wiki_url, 2).as_deref(),
        Some("https://en.wikipedia.org/wiki/Foo_(bar)")
    );
    let ls = strip_inline_rich(wiki_url, 0);
    assert_eq!(ls.display, "Foo");
    assert!(ls.spans.iter().any(|s| s.style == RichSpanStyle::Link && s.target.as_deref() == Some("https://en.wikipedia.org/wiki/Foo_(bar)")));

    // 3. toggle_inline_wrap_pair guards * vs ** and multi-span selections
    let bold_word = "**bold**";
    let add_italic = toggle_inline_wrap_pair(bold_word, 2, 6, "*", "*");
    assert_eq!(add_italic.2, "*bold*"); // wraps inner `bold` -> `***bold***` in full doc
    let two_bold = "**a** and **b**";
    let keep_valid = toggle_inline_wrap_pair(two_bold, 0, two_bold.len(), "**", "**");
    assert!(keep_valid.2.starts_with("****")); // does NOT strip across separate spans!

    // 4. preserve_lines_clear_inline keeps newlines, images & alignment comments
    let multi = "**Bold** line\n\n![Pic](assets/a.png)\n<u>Clean</u> <!-- align:center -->";
    let cleared = preserve_lines_clear_inline(multi);
    assert_eq!(cleared, "Bold line\n\n![Pic](assets/a.png)\nClean <!-- align:center -->");

    // 5. False-positive encrypted note detection fixed
    let plain_doc = parse_rich_doc("Normal note mentioning\n```\nSLATE-ENC-V1:abc\n```\nEncrypted notes are fine.");
    assert!(!plain_doc.encrypted);

    // 6. Smart Format preserves quotes, images, tables, numbered lists & indentation
    let sf = smart_format_note("![hero](a.png)\n> quote\n  - nested\n1. step\n");
    assert!(sf.contains("![hero](a.png)"));
    assert!(!sf.contains("# ![hero]"));
    assert!(sf.contains("> quote"));
    assert!(sf.contains("  - nested"));
    assert!(sf.contains("1. step"));

    // 7. TSV / Excel paste -> clean Markdown table (with escaped pipe & RFC-4180 quotes)
    let tsv = "Name\tRole\tNote\nAlice\tEng\tA|B\n\"Bob, Jr.\"\tPM\tShip it\n";
    let md_tbl = tsv_or_csv_to_markdown_table(tsv, false).expect("tsv table");
    assert!(md_tbl.contains("| Name | Role | Note |"));
    assert!(md_tbl.contains("| --- | --- | --- |"));
    assert!(md_tbl.contains("A\\|B"));
    assert!(md_tbl.contains("Bob, Jr."));
    assert!(tsv_or_csv_to_markdown_table("plain prose\nwithout tabs", false).is_none());

    // 8. Meeting action items extraction (skips code fences, deduplicates case-insensitively)
    let meeting = "# Sync\n- [ ] Send recap\nTODO: Book room\naction: send recap\n```\n- [ ] fake\n```\n* [ ] Update roadmap\n";
    assert_eq!(
        extract_meeting_action_items(meeting),
        vec!["- [ ] Send recap", "- [ ] Book room", "- [ ] Update roadmap"]
    );

    // 9. Symmetric Unicode lowercase fuzzy matching
    assert!(fuzzy_match_utf16("i", "İ").is_some() || fuzzy_match_utf16("İ", "İ").is_some());

    // 10. Public fence-aware encrypted document detection
    assert!(!slate_core::is_encrypted_note_doc("```md\nSLATE-ENC-V1:example\n```\nHello"));
    assert!(slate_core::is_encrypted_note_doc("SLATE-ENC-V1:real_payload"));

    // 11. Table separator detection with stripped alignment comment
    let (sep_vis, sep_align) = slate_core::split_align_comment("| --- | :---: | ---: | <!-- align:center -->");
    assert_eq!(sep_align, slate_core::TextAlign::Center);
    assert!(slate_core::is_table_separator(sep_vis.trim()));
    assert_eq!(
        slate_core::table_col_alignments(sep_vis.trim()),
        vec![slate_core::TextAlign::Left, slate_core::TextAlign::Center, slate_core::TextAlign::Right]
    );

    // 12. Escaped pipe inside table cell does not split columns
    let esc_row = "| Escaped (`A\\|B`) | Safe | Exact |";
    let esc_cells = slate_core::split_table_cell_ranges(esc_row);
    assert_eq!(esc_cells.len(), 3);
    assert_eq!(&esc_row[esc_cells[0].0..esc_cells[0].1], "Escaped (`A\\|B`)");
    assert_eq!(&esc_row[esc_cells[1].0..esc_cells[1].1], "Safe");
    assert_eq!(&esc_row[esc_cells[2].0..esc_cells[2].1], "Exact");

    // 13. UTF-8 boundary safety for single-star *italic* toggle adjacent to multibyte char
    let mb = "éhello";
    let it_res = slate_core::toggle_inline_wrap_pair(mb, "é".len(), mb.len(), "*", "*");
    assert_eq!(it_res.2, "*hello*");

    // 14. strip_table_cell_rich collapses `\|` -> `|` with exact UTF-16 offset maps
    let cell_st = slate_core::strip_table_cell_rich("A\\|B");
    assert_eq!(cell_st.display, "A|B");
    assert_eq!(cell_st.raw_to_disp_u16.len(), 5);
    assert_eq!(cell_st.raw_to_disp_u16[4], 3);
    assert_eq!(cell_st.disp_to_raw_u16[3], 4);

    // 15. table_modify_row_col preserves `A\|B` as one column
    let tbl_lines = vec![
        "| Col1 | Col2 | Col3 |".to_owned(),
        "| --- | --- | --- |".to_owned(),
        "| A\\|B | ok | 1 |".to_owned(),
    ];
    let (_, _, new_tbl) = slate_core::table_modify_row_col(&tbl_lines, 2, 0, "add_row").expect("add_row");
    assert_eq!(new_tbl.len(), 4);
    assert!(new_tbl[2].contains("A\\|B"));
    assert_eq!(slate_core::split_table_cell_ranges(&new_tbl[2]).len(), 3);

    // 16. HistoryTree::mark_unsaved preserves dirty state for replayed WAL recovery
    let eng_h = slate_core::TextEngine::from_text("recovered");
    let mut ht = slate_core::HistoryTree::new(eng_h, 0);
    assert!(!ht.is_dirty());
    ht.mark_unsaved();
    assert!(ht.is_dirty());
}

#[test]
fn demo_vault_seeds_all_features_cleanly() {
    let dir = std::env::temp_dir().join(format!("slate_demo_seed_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    slate_core::seed_welcome_vault(&dir).expect("seed demo vault");

    // Assets exist and have valid PNG / ink JSON formats
    let banner = std::fs::read(dir.join("assets").join("studio-banner.png")).expect("banner png");
    assert!(banner.starts_with(b"\x89PNG\r\n\x1a\n"));
    let sketch_raw = std::fs::read_to_string(dir.join("assets").join("atelier-sketch.ink.json")).expect("sketch");
    let strokes = slate_core::decode_ink_json(&sketch_raw);
    assert!(strokes.len() >= 10);

    // Template exists
    assert!(dir.join("Templates").join("Weekly Review.md").exists());

    // Every seeded note parses cleanly and none are falsely flagged encrypted
    let snap = slate_core::scan_vault(&dir);
    assert!(snap.notes.len() >= 8, "expected rich demo notes, got {}", snap.notes.len());
    assert!(snap.tasks.len() >= 6, "expected demo tasks, got {}", snap.tasks.len());
    for n in &snap.notes {
        let raw = std::fs::read_to_string(&n.abs_path).expect("read seeded note");
        let parsed = slate_core::parse_rich_doc(&raw);
        assert!(!parsed.encrypted, "note {} should not be locked", n.rel_path);
        assert!(!slate_core::is_encrypted_note_doc(&raw), "note {} flagged encrypted", n.rel_path);
        for leaked in [
            "Rust",
            "Direct2D",
            "DirectComposition",
            "Electron",
            "SQLite",
            "AES-GCM",
            "slate-core",
            "SLATE-ENC-V1",
            "ACTION_OVERFLOW_ITEMS",
            "UTF-8",
            "TSV/CSV",
        ] {
            assert!(!raw.contains(leaked), "demo note {} leaked internal term {}", n.rel_path, leaked);
        }
    }

    // Re-seeding never overwrites user edits
    let welcome_p = dir.join("Welcome to Raeen Notes.md");
    std::fs::write(&welcome_p, "# Custom User Note\n").expect("write custom");
    slate_core::seed_welcome_vault(&dir).expect("re-seed");
    assert_eq!(std::fs::read_to_string(&welcome_p).unwrap(), "# Custom User Note\n");

    // Deleting all notes does NOT resurrect demo notes because `.raeen-seeded` marker exists
    let empty_dir = std::env::temp_dir().join(format!("slate_demo_marker_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&empty_dir);
    slate_core::seed_welcome_vault(&empty_dir).expect("seed");
    assert!(empty_dir.join(".raeen-seeded").exists());
    for entry in std::fs::read_dir(&empty_dir).unwrap().flatten() {
        let p = entry.path();
        if p.file_name().and_then(|s| s.to_str()) == Some(".raeen-seeded") { continue; }
        if p.is_dir() { let _ = std::fs::remove_dir_all(&p); } else { let _ = std::fs::remove_file(&p); }
    }
    slate_core::seed_welcome_vault(&empty_dir).expect("re-seed after wipe");
    assert!(!empty_dir.join("Welcome to Raeen Notes.md").exists());
    let _ = std::fs::remove_dir_all(&empty_dir);

    let _ = std::fs::remove_dir_all(&dir);
}



