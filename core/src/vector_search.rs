use std::collections::HashMap;

/// Compact embedding dimension stored as `int8` BLOBs inside `vault-index.db`.
pub const VEC_DIM: usize = 128;

/// Computes a deterministic, zero-dependency 128-dim L2-normalized `int8`
/// semantic/morphological embedding using signed feature hashing over
/// weighted title/body word tokens + character trigrams.
///
/// Serves as an instant, zero-model baseline that pairs with external
/// ONNX/BYOM embeddings through the exact same `dot_i8` + RRF pipeline.
pub fn embed_text_128(title: &str, tags: &str, body: &str) -> [i8; VEC_DIM] {
    let mut acc = [0.0f32; VEC_DIM];
    hash_tokens(&title.to_lowercase(), 2.4, &mut acc);
    hash_tokens(&tags.to_lowercase(), 2.0, &mut acc);
    // Cap scanned body to first ~16 KB so huge logs embed in < 0.1 ms.
    let mut body_cut = body.len().min(16 * 1024);
    while body_cut > 0 && !body.is_char_boundary(body_cut) {
        body_cut -= 1;
    }
    hash_tokens(&body[..body_cut].to_lowercase(), 1.0, &mut acc);

    let norm_sq: f32 = acc.iter().map(|v| v * v).sum();
    if norm_sq <= 1e-12 {
        return [0i8; VEC_DIM];
    }
    let inv_norm = 127.0 / norm_sq.sqrt();
    let mut out = [0i8; VEC_DIM];
    for (dst, &src) in out.iter_mut().zip(acc.iter()) {
        *dst = (src * inv_norm).round().clamp(-127.0, 127.0) as i8;
    }
    out
}

fn hash_tokens(text: &str, weight: f32, acc: &mut [f32; VEC_DIM]) {
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if word.len() < 2 {
            continue;
        }
        // Whole-word hash
        let h = fnv1a_64(word.as_bytes());
        let idx = (h as usize) & (VEC_DIM - 1);
        let sign = if (h >> 63) == 0 { 1.0 } else { -1.0 };
        acc[idx] += sign * weight * 1.6;

        // Character 3-grams for morphological & typo resilience
        let chars: Vec<char> = word.chars().take(24).collect();
        if chars.len() >= 3 {
            let mut tri_buf = [0u8; 16];
            for win in chars.windows(3) {
                let mut pos = 0usize;
                for &c in win {
                    let mut tmp = [0u8; 4];
                    let slice = c.encode_utf8(&mut tmp).as_bytes();
                    if pos + slice.len() <= tri_buf.len() {
                        tri_buf[pos..pos + slice.len()].copy_from_slice(slice);
                        pos += slice.len();
                    }
                }
                let th = fnv1a_64(&tri_buf[..pos]);
                let tidx = (th as usize) & (VEC_DIM - 1);
                let tsign = if (th >> 63) == 0 { 1.0 } else { -1.0 };
                acc[tidx] += tsign * weight * 0.7;
            }
        }
    }
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Computes exact signed `int8` dot product using AVX2 when available
/// (with zero-dependency scalar fallback).
#[inline]
pub fn dot_i8(a: &[i8], b: &[i8]) -> i32 {
    if a.len() != b.len() || a.is_empty() {
        return 0;
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if is_x86_feature_detected!("avx2") && a.len() >= 16 {
            // SAFETY: runtime check confirmed AVX2 support.
            return unsafe { dot_i8_avx2(a, b) };
        }
    }
    dot_i8_scalar(a, b)
}

#[inline]
pub fn dot_i8_scalar(a: &[i8], b: &[i8]) -> i32 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x as i32) * (y as i32))
        .sum()
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn dot_i8_avx2(a: &[i8], b: &[i8]) -> i32 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let mut i = 0usize;
    let mut acc = _mm256_setzero_si256();
    while i + 16 <= a.len() {
        // SAFETY: `i + 16 <= a.len() == b.len()`.
        let va8 = unsafe { _mm_loadu_si128(a.as_ptr().add(i) as *const __m128i) };
        let vb8 = unsafe { _mm_loadu_si128(b.as_ptr().add(i) as *const __m128i) };
        let va16 = _mm256_cvtepi8_epi16(va8);
        let vb16 = _mm256_cvtepi8_epi16(vb8);
        let prod32 = _mm256_madd_epi16(va16, vb16);
        acc = _mm256_add_epi32(acc, prod32);
        i += 16;
    }

    let mut lanes = [0i32; 8];
    // SAFETY: `lanes` holds 8 `i32`s = 256 bits.
    unsafe {
        _mm256_storeu_si256(lanes.as_mut_ptr() as *mut __m256i, acc);
    }
    let mut sum: i32 = lanes.iter().sum();
    while i < a.len() {
        sum += (a[i] as i32) * (b[i] as i32);
        i += 1;
    }
    sum
}

/// Cosine similarity for `i8` vectors in `[-1.0, 1.0]`.
#[inline]
pub fn cosine_i8(a: &[i8], b: &[i8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot = dot_i8(a, b) as f32;
    let na = dot_i8(a, a) as f32;
    let nb = dot_i8(b, b) as f32;
    let denom = (na * nb).sqrt();
    if denom <= 1e-6 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

/// Reciprocal Rank Fusion merging ordered FTS5 BM25 hits and vector similarity hits.
pub fn reciprocal_rank_fusion<K: Eq + std::hash::Hash + Clone>(
    bm25_ranked: &[K],
    vector_ranked: &[K],
    k_const: f32,
) -> Vec<(K, f32)> {
    let mut scores: HashMap<K, f32> = HashMap::new();
    let k = k_const.max(1.0);
    for (rank, item) in bm25_ranked.iter().enumerate() {
        *scores.entry(item.clone()).or_insert(0.0) += 1.0 / (k + rank as f32 + 1.0);
    }
    for (rank, item) in vector_ranked.iter().enumerate() {
        *scores.entry(item.clone()).or_insert(0.0) += 1.0 / (k + rank as f32 + 1.0);
    }
    let mut list: Vec<(K, f32)> = scores.into_iter().collect();
    list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    list
}
