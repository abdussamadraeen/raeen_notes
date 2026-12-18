use std::time::Instant;

use crate::text_engine::TextEngine;
use crate::text_finder::{find_all, SearchOptions};

#[derive(Clone, Debug)]
pub struct BenchReport {
    pub bytes: usize,
    pub lines: usize,
    pub index_ms: f64,
    pub throughput_mb_s: f64,
    pub lookup_1k_ms: f64,
    pub edit_100k_ms: f64,
    pub search_ms: f64,
    pub search_hits: usize,
}

pub fn run_synthetic_bench(target_bytes: usize) -> BenchReport {
    let line = "2026-12-18 INFO  slate core bench line: fast zero-copy piece tree rope with utf-8 & avx2 indexing.\n";
    let mut raw = Vec::with_capacity(target_bytes);
    while raw.len() + line.len() <= target_bytes {
        raw.extend_from_slice(line.as_bytes());
    }
    let bytes = raw.len();

    let t0 = Instant::now();
    let engine = TextEngine::from_bytes(raw);
    let index_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let lines = engine.line_count();
    let throughput_mb_s = (bytes as f64 / (1024.0 * 1024.0)) / (index_ms / 1000.0).max(1e-9);

    let t1 = Instant::now();
    let mut sink = 0usize;
    for i in 0..1000 {
        let l = (i * 997) % lines;
        sink = sink.wrapping_add(engine.line_start_byte(l));
    }
    std::hint::black_box(sink);
    let lookup_1k_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let mut edit_engine = TextEngine::from_text("hello world\n");
    let t2 = Instant::now();
    for i in 0..100_000 {
        let pos = (i * 7) % (edit_engine.len_bytes() + 1);
        edit_engine.insert(pos, "a");
    }
    let edit_100k_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    let hits = find_all(
        &engine,
        "avx2 indexing",
        SearchOptions {
            case_sensitive: true,
            regex: false,
            max_results: 100_000,
        },
    )
    .map(|v| v.len())
    .unwrap_or(0);
    let search_ms = t3.elapsed().as_secs_f64() * 1000.0;

    BenchReport {
        bytes,
        lines,
        index_ms,
        throughput_mb_s,
        lookup_1k_ms,
        edit_100k_ms,
        search_ms,
        search_hits: hits,
    }
}
