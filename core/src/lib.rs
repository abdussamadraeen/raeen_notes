pub mod bench_suite;
pub mod history_tree;
pub mod json_mini;
pub mod safety_log;
pub mod syntax_hint;
pub mod text_chunk;
pub mod text_engine;
pub mod text_finder;

pub use history_tree::{CoalesceKind, HistoryEntry, HistoryNode, HistoryTree};
pub use json_mini::Json;
pub use safety_log::{crc32c, crc32c_update, path_hash_hex, LogOp, RecoveredDoc, SafetyLog};
pub use syntax_hint::{highlight_markdown_line, SpanKind, StyleSpan};
pub use text_chunk::{
    compute_stats, is_char_boundary, next_grapheme, next_word, prev_grapheme, prev_word,
    snap_boundary_backward, snap_boundary_forward, snap_chunk_boundary, word_range_at, ByteBlock,
    ByteStore, TextChunk, TextStats,
};
pub use text_engine::{LineEnding, TextEngine, DEFAULT_INDEX_CHUNK_BYTES};
pub use text_finder::{find_all, find_next, replace_all, MatchRange, MiniRegex, SearchOptions};
