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
    build_daily_note_content, commands_registry_json, expand_template,
    extract_meeting_action_items, extract_unfinished_tasks, fuzzy_match_utf16, meeting_template,
    project_brief_template, slash_expansion, tsv_or_csv_to_markdown_table, PaletteCommandSpec,
    SlashOptionSpec, PALETTE_SPECS, SLASH_COMMANDS, TABLE_TEMPLATE_3X3,
};
pub use diff_engine::{diff_engines, myers_line_diff, DiffKind, DiffRow};
pub use display_map::{detect_fold_region, DisplayMap, FoldKind, FoldRegion};
pub use history_tree::{CoalesceKind, HistoryEntry, HistoryNode, HistoryTree};
pub use ink_model::{
    catmull_rom_cubics, compute_velocity_widths, decode_ink_json, encode_ink_json,
    erase_stroke_split, hsv_to_rgb, lasso_select_indices, optimize_stroke_with_widths,
    pencil_grain_dots, point_to_segment_dist_sq, recognize_and_snap_shape, rgb_to_hsv,
    spectrum_bar_pick, split_polyline_by_eraser, streamline_point, stroke_hits_point,
    stroke_ribbon_polygon, sv_square_pick, InkStroke, InkTool, PaperStyle, Spring,
    StrokeInertia, INK_PALETTE_RGB,
};
pub use json_mini::Json;
pub use macro_recorder::{MacroOp, MacroRecorder};
pub use merge_diff::{merge_three_way, MergeResult};
pub use mindmap::{parse_outline_tree, MindMapEdge, MindMapLayout, MindMapNode};
pub use rich_doc::{
    auto_detect_indent_unit, auto_pair_action, build_markdown_table, clean_markdown_text,
    comment_token_for_path, delete_duplicate_lines_smart, enclosing_color_span,
    enclosing_inline_pair, enclosing_inline_span, expand_selection_range, extract_outline_headings,
    find_matching_bracket, inline_close_advance, inline_extra_styles_at_cursor,
    inline_styles_at_cursor, is_encrypted_note_doc, is_table_separator, join_lines_smart, parse_color_span_open,
    parse_numbered_prefix, parse_fence_marker, parse_rich_doc, preserve_lines_clear_inline,
    renumber_numbered_list_lines, rich_doc_to_json,
    rich_link_at_line_byte, set_line_alignment, set_table_col_alignment,
    should_delete_empty_pair, smart_code_newline_plan, smart_enter_continuation, sort_lines_smart,
    split_align_comment, split_table_cell_ranges, sticky_heading_trail, strip_inline_rich,
    strip_table_cell_rich, table_col_alignments, table_modify_row_col, toggle_comments_lines, toggle_inline_wrap_pair,
    toggle_inline_wrap_text, transform_text_case, trim_trailing_ws_lines, unescaped_pipe_indices,
    AutoPairOutcome, CaseTransform, OutlineHeading,
    RichBlock, RichBlockKind, RichDocument, RichSpan, RichSpanStyle, RichTableCell,
    StrippedRichText, TextAlign,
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
    find_word_occurrences_in_line, identifier_word_under_caret, preserve_case_replacement,
    replace_all, replace_all_with_options, MatchRange, MiniRegex, SearchOptions,
};
pub use theme_tokens::{theme_tokens, Rgba, ThemeId, ThemeTokens};
pub use vault_fs::{
    asset_hash_hex, create_folder_rel, create_note_file, delete_folder_rel, empty_trash_dir,
    filter_notes, move_note_to_folder, rename_folder_rel, resolve_note_asset, resolve_wikilink,
    restore_note_file, save_asset_dedup, save_file_atomic, sanitize_vault_rel, scan_vault,
    seed_welcome_vault, set_note_meta_in_file, toggle_task_in_file, trash_note_file,
    vault_snapshot_to_json, verify_inside_vault, VaultFolderInfo, VaultNoteInfo, VaultSnapshot,
    VaultTaskInfo,
};
pub use vault_meta::{
    format_media_embed, frontmatter_body_start_line, parse_media_attrs, parse_media_embed,
    parse_note_metadata, parse_task_prefix, set_frontmatter_field, toggle_task_line, CardColor,
    MediaAlign, MediaAttrs, ParsedNote, TaskItem,
};
pub use vector_search::{
    cosine_i8, dot_i8, dot_i8_scalar, embed_text_128, reciprocal_rank_fusion, VEC_DIM,
};
