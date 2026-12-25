pub mod ai_format;
pub mod bench_suite;
pub mod commands;
pub mod diff_engine;
pub mod display_map;
pub mod history_tree;
pub mod ink_model;
pub mod json_mini;
pub mod macro_recorder;
pub mod merge_diff;
pub mod mindmap;
pub mod rich_doc;
pub mod safety_log;
pub mod syntax_hint;
pub mod text_chunk;
pub mod text_engine;
pub mod text_finder;
pub mod theme_tokens;
pub mod vault_fs;
pub mod vault_meta;
pub mod vector_search;

pub use ai_format::smart_format_note;
pub use commands::{
    commands_registry_json, fuzzy_match_utf16, meeting_template, project_brief_template,
    slash_expansion, PaletteCommandSpec, SlashOptionSpec, PALETTE_SPECS, SLASH_COMMANDS,
    TABLE_TEMPLATE_3X3,
};
pub use diff_engine::{diff_engines, myers_line_diff, DiffKind, DiffRow};
pub use display_map::{detect_fold_region, DisplayMap, FoldKind, FoldRegion};
pub use history_tree::{CoalesceKind, HistoryEntry, HistoryNode, HistoryTree};
pub use ink_model::{
    catmull_rom_cubics, decode_ink_json, encode_ink_json, point_to_segment_dist_sq,
    recognize_and_snap_shape, stroke_hits_point, InkStroke, InkTool, PaperStyle, StrokeInertia,
    INK_PALETTE_RGB,
};
pub use json_mini::Json;
pub use macro_recorder::{MacroOp, MacroRecorder};
pub use merge_diff::{merge_three_way, MergeResult};
pub use mindmap::{parse_outline_tree, MindMapEdge, MindMapLayout, MindMapNode};
pub use rich_doc::{
    auto_pair_action, build_markdown_table, clean_markdown_text, extract_outline_headings,
    find_matching_bracket, inline_close_advance, inline_styles_at_cursor, is_table_separator,
    parse_numbered_prefix, parse_rich_doc, rich_doc_to_json, rich_link_at_line_byte,
    should_delete_empty_pair, smart_enter_continuation, split_table_cell_ranges, strip_inline_rich,
    table_modify_row_col, toggle_inline_wrap_text, AutoPairOutcome, OutlineHeading, RichBlock,
    RichBlockKind, RichDocument, RichSpan, RichSpanStyle, RichTableCell, StrippedRichText,
};
pub use safety_log::{crc32c, crc32c_update, path_hash_hex, LogOp, RecoveredDoc, SafetyLog};
pub use syntax_hint::{highlight_markdown_line, SpanKind, StyleSpan};
pub use text_chunk::{
    compute_stats, is_char_boundary, next_grapheme, next_word, prev_grapheme, prev_word,
    snap_boundary_backward, snap_boundary_forward, snap_chunk_boundary, word_range_at, ByteBlock,
    ByteStore, TextChunk, TextStats,
};
pub use text_engine::{LineEnding, TextEngine, DEFAULT_INDEX_CHUNK_BYTES};
pub use text_finder::{
    filter_whole_word_matches, find_all, find_all_with_word, find_next,
    preserve_case_replacement, replace_all, replace_all_with_options, MatchRange, MiniRegex,
    SearchOptions,
};
pub use theme_tokens::{theme_tokens, Rgba, ThemeId, ThemeTokens};
pub use vault_fs::{
    asset_hash_hex, create_folder_rel, create_note_file, empty_trash_dir, filter_notes,
    move_note_to_folder, rename_folder_rel, resolve_note_asset, resolve_wikilink,
    restore_note_file, save_asset_dedup, save_file_atomic, scan_vault, seed_welcome_vault,
    set_note_meta_in_file, toggle_task_in_file, trash_note_file, vault_snapshot_to_json,
    VaultFolderInfo, VaultNoteInfo, VaultSnapshot, VaultTaskInfo,
};
pub use vault_meta::{
    format_media_embed, frontmatter_body_start_line, parse_media_attrs, parse_media_embed,
    parse_note_metadata, parse_task_prefix, set_frontmatter_field, toggle_task_line, CardColor,
    MediaAlign, MediaAttrs, ParsedNote, TaskItem,
};
pub use vector_search::{
    cosine_i8, dot_i8, dot_i8_scalar, embed_text_128, reciprocal_rank_fusion, VEC_DIM,
};
