pub mod ai_format;
pub mod bench_suite;
pub mod diff_engine;
pub mod display_map;
pub mod history_tree;
pub mod json_mini;
pub mod macro_recorder;
pub mod merge_diff;
pub mod mindmap;
pub mod safety_log;
pub mod syntax_hint;
pub mod text_chunk;
pub mod text_engine;
pub mod text_finder;
pub mod vault_meta;
pub mod vector_search;

pub use ai_format::smart_format_note;
pub use diff_engine::{diff_engines, myers_line_diff, DiffKind, DiffRow};
pub use display_map::{detect_fold_region, DisplayMap, FoldKind, FoldRegion};
pub use history_tree::{CoalesceKind, HistoryEntry, HistoryNode, HistoryTree};
pub use json_mini::Json;
pub use macro_recorder::{MacroOp, MacroRecorder};
pub use merge_diff::{merge_three_way, MergeResult};
pub use mindmap::{parse_outline_tree, MindMapEdge, MindMapLayout, MindMapNode};
pub use safety_log::{crc32c, crc32c_update, path_hash_hex, LogOp, RecoveredDoc, SafetyLog};
pub use syntax_hint::{highlight_markdown_line, SpanKind, StyleSpan};
pub use text_chunk::{
    compute_stats, is_char_boundary, next_grapheme, next_word, prev_grapheme, prev_word,
    snap_boundary_backward, snap_boundary_forward, snap_chunk_boundary, word_range_at, ByteBlock,
    ByteStore, TextChunk, TextStats,
};
pub use text_engine::{LineEnding, TextEngine, DEFAULT_INDEX_CHUNK_BYTES};
pub use text_finder::{find_all, find_next, replace_all, MatchRange, MiniRegex, SearchOptions};
pub use vault_meta::{
    format_media_embed, frontmatter_body_start_line, parse_media_attrs, parse_media_embed,
    parse_note_metadata, parse_task_prefix, set_frontmatter_field, toggle_task_line, CardColor,
    MediaAlign, MediaAttrs, ParsedNote, TaskItem,
};
pub use vector_search::{
    cosine_i8, dot_i8, dot_i8_scalar, embed_text_128, reciprocal_rank_fusion, VEC_DIM,
};
