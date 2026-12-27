use std::ptr;

use windows::core::w;
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDecrypt, BCryptDestroyKey, BCryptEncrypt,
    BCryptGenerateSymmetricKey, BCryptGenRandom, BCryptHash, BCryptOpenAlgorithmProvider,
    BCryptSetProperty, BCRYPT_AES_ALGORITHM, BCRYPT_ALG_HANDLE, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO,
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION, BCRYPT_CHAINING_MODE, BCRYPT_CHAIN_MODE_GCM,
    BCRYPT_KEY_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCRYPT_SHA256_ALGORITHM,
    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};

const PBKDF2_ITERS: u64 = 100_000;
const ENVELOPE_PREFIX: &str = "SLATE-ENC-V1:";

#[inline]
fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf {
        unsafe { ptr::write_volatile(b, 0); }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Probes Windows CNG (`bcrypt.dll`) for native post-quantum ML-KEM / ML-DSA provider support.
pub fn probe_pqc_algorithms() -> (bool, bool) {
    let mut mlkem = false;
    let mut mldsa = false;
    unsafe {
        let mut h = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(
            &mut h,
            w!("ML-KEM"),
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .is_ok()
        {
            mlkem = true;
            let _ = BCryptCloseAlgorithmProvider(h, 0);
        }
        let mut h2 = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(
            &mut h2,
            w!("ML-DSA"),
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .is_ok()
        {
            mldsa = true;
            let _ = BCryptCloseAlgorithmProvider(h2, 0);
        }
    }
    (mlkem, mldsa)
}

/// Computes SHA-256 hex digest using Windows CNG (`bcrypt.dll`), zero third-party deps.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hash = [0u8; 32];
    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .is_ok()
        {
            let _ = BCryptHash(alg, None, data, &mut hash);
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
    }
    let mut s = String::with_capacity(64);
    for b in hash {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn random_bytes(out: &mut [u8]) -> Result<(), String> {
    let st = unsafe {
        BCryptGenRandom(None, out, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
    };
    if st.is_err() {
        return Err("BCryptGenRandom failed".to_owned());
    }
    Ok(())
}

/// Pure-Rust HMAC-SHA256 using Windows CNG SHA-256 primitive for PBKDF2-SHA256 key derivation.
fn cng_sha256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .is_ok()
        {
            let _ = BCryptHash(alg, None, data, &mut out);
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
    }
    out
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let mut h = cng_sha256(key);
        k_block[..32].copy_from_slice(&h);
        zeroize_bytes(&mut h);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let mut inner_hash = cng_sha256(&inner);
    let mut outer = Vec::with_capacity(96);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    let out = cng_sha256(&outer);
    zeroize_bytes(&mut k_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    zeroize_bytes(&mut inner);
    zeroize_bytes(&mut inner_hash);
    zeroize_bytes(&mut outer);
    out
}

fn derive_key_aes256(passphrase: &str, salt: &[u8; 16]) -> [u8; 32] {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    let ok = unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0x0000_0008), // BCRYPT_ALG_HANDLE_HMAC_FLAG
        )
        .is_ok()
    };
    if ok {
        let mut key = [0u8; 32];
        let mut salt_blk = Vec::with_capacity(20);
        salt_blk.extend_from_slice(salt);
        salt_blk.extend_from_slice(&1u32.to_be_bytes());
        let mut u = [0u8; 32];
        let st = unsafe { BCryptHash(alg, Some(passphrase.as_bytes()), &salt_blk, &mut u) };
        if st.is_ok() {
            key.copy_from_slice(&u);
            for _ in 1..PBKDF2_ITERS {
                let mut next = [0u8; 32];
                let _ = unsafe { BCryptHash(alg, Some(passphrase.as_bytes()), &u, &mut next) };
                for i in 0..32 {
                    key[i] ^= next[i];
                }
                u = next;
                zeroize_bytes(&mut next);
            }
            zeroize_bytes(&mut u);
            zeroize_bytes(&mut salt_blk);
            unsafe {
                let _ = BCryptCloseAlgorithmProvider(alg, 0);
            }
            return key;
        }
        zeroize_bytes(&mut salt_blk);
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
    }
    // Fallback using pure HMAC helper at full PBKDF2_ITERS so keys always match primary path!
    let mut salt_blk = Vec::with_capacity(20);
    salt_blk.extend_from_slice(salt);
    salt_blk.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(passphrase.as_bytes(), &salt_blk);
    let mut key = u;
    for _ in 1..PBKDF2_ITERS {
        u = hmac_sha256(passphrase.as_bytes(), &u);
        for i in 0..32 {
            key[i] ^= u[i];
        }
    }
    zeroize_bytes(&mut u);
    zeroize_bytes(&mut salt_blk);
    key
}

fn open_aes_gcm_key(key_bytes: &[u8; 32]) -> Result<(BCRYPT_ALG_HANDLE, BCRYPT_KEY_HANDLE), String> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    if unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_AES_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
    }
    .is_err()
    {
        return Err("open AES provider failed".to_owned());
    }
    let mode_bytes: Vec<u8> = unsafe { BCRYPT_CHAIN_MODE_GCM.to_string() }
        .unwrap_or_default()
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(|u| u.to_le_bytes())
        .collect();
    if unsafe { BCryptSetProperty(alg.into(), BCRYPT_CHAINING_MODE, &mode_bytes, 0) }.is_err() {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
        return Err("set GCM mode failed".to_owned());
    }
    let mut key = BCRYPT_KEY_HANDLE::default();
    if unsafe { BCryptGenerateSymmetricKey(alg, &mut key, None, key_bytes, 0) }.is_err() {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
        return Err("generate AES key failed".to_owned());
    }
    Ok((alg, key))
}

/// Encrypts `plaintext` with AES-256-GCM into a plain UTF-8 Markdown envelope (`encrypted: true`).
pub fn encrypt_note_markdown(title: &str, plaintext: &str, passphrase: &str) -> Result<String, String> {
    if passphrase.is_empty() {
        return Err("Passphrase cannot be empty".to_owned());
    }
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    random_bytes(&mut salt)?;
    random_bytes(&mut nonce)?;
    let mut key_bytes = derive_key_aes256(passphrase, &salt);
    let key_res = open_aes_gcm_key(&key_bytes);
    zeroize_bytes(&mut key_bytes);
    let (alg, key) = key_res?;

    let mut tag = [0u8; 16];
    let mut auth = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: nonce.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: tag.len() as u32,
        ..Default::default()
    };

    let pt = plaintext.as_bytes();
    let mut ct = vec![0u8; pt.len()];
    let mut written = 0u32;
    let res = unsafe {
        BCryptEncrypt(
            key,
            Some(pt),
            Some(&mut auth as *mut _ as *mut _),
            None,
            Some(&mut ct),
            &mut written,
            windows::Win32::Security::Cryptography::BCRYPT_FLAGS(0),
        )
    };
    unsafe {
        let _ = BCryptDestroyKey(key);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
    }
    if res.is_err() {
        return Err("AES-256-GCM encrypt failed".to_owned());
    }
    ct.truncate(written as usize);

    let mut payload = Vec::with_capacity(16 + 12 + 16 + ct.len());
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&nonce);
    payload.extend_from_slice(&tag);
    payload.extend_from_slice(&ct);
    let b64 = base64_encode(&payload);

    let sanitized_title: String = title
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c.is_control() { ' ' } else { c })
        .collect::<String>()
        .replace("---", "- - -");
    let clean_title = if sanitized_title.trim().is_empty() {
        "Locked Note".to_owned()
    } else {
        sanitized_title.trim().to_owned()
    };
    Ok(format!(
        "---\ntitle: {clean_title}\nencrypted: true\ncipher: aes-256-gcm\n---\n\n{ENVELOPE_PREFIX}{b64}\n"
    ))
}

pub fn decrypt_note_markdown(raw_md: &str, passphrase: &str) -> Result<String, String> {
    let raw = raw_md.strip_prefix('\u{FEFF}').unwrap_or(raw_md);
    // Skip YAML frontmatter block if present so a note title containing the prefix cannot spoof the payload.
    let body_search_start = if let Some(after_open) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) {
        let open_len = raw.len() - after_open.len();
        after_open
            .find("\n---")
            .map(|p| open_len + p + 4)
            .unwrap_or(0)
    } else {
        0
    };
    let idx_rel = raw[body_search_start..]
        .find(ENVELOPE_PREFIX)
        .ok_or_else(|| "Note is not in encrypted SLATE-ENC-V1 format".to_owned())?;
    let idx = body_search_start + idx_rel;
    let b64: String = raw[idx + ENVELOPE_PREFIX.len()..]
        .chars()
        .take_while(|c| !c.is_whitespace())
        .collect();
    let bytes = base64_decode(&b64)?;
    if bytes.len() < 44 {
        return Err("Encrypted payload is truncated".to_owned());
    }
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    let mut tag = [0u8; 16];
    salt.copy_from_slice(&bytes[..16]);
    nonce.copy_from_slice(&bytes[16..28]);
    tag.copy_from_slice(&bytes[28..44]);
    let ct = &bytes[44..];

    let mut key_bytes = derive_key_aes256(passphrase, &salt);
    let key_res = open_aes_gcm_key(&key_bytes);
    zeroize_bytes(&mut key_bytes);
    let (alg, key) = key_res?;
    let mut auth = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: nonce.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: tag.len() as u32,
        ..Default::default()
    };

    let mut pt = vec![0u8; ct.len()];
    let mut written = 0u32;
    let res = unsafe {
        BCryptDecrypt(
            key,
            Some(ct),
            Some(&mut auth as *mut _ as *mut _),
            None,
            Some(&mut pt),
            &mut written,
            windows::Win32::Security::Cryptography::BCRYPT_FLAGS(0),
        )
    };
    unsafe {
        let _ = BCryptDestroyKey(key);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
    }
    if res.is_err() {
        zeroize_bytes(&mut pt);
        return Err("Wrong passphrase or corrupted note".to_owned());
    }
    pt.truncate(written as usize);
    String::from_utf8(pt).map_err(|err| {
        let mut bad = err.into_bytes();
        zeroize_bytes(&mut bad);
        "Decrypted data is not valid UTF-8".to_owned()
    })
}

const B64_TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TBL[((n >> 18) & 63) as usize] as char);
        out.push(B64_TBL[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { B64_TBL[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64_TBL[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() % 4 != 0 {
        return Err("invalid base64 length".to_owned());
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let v0 = val(chunk[0]).ok_or("invalid base64 char")?;
        let v1 = val(chunk[1]).ok_or("invalid base64 char")?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        let v2 = if pad2 { 0 } else { val(chunk[2]).ok_or("invalid base64 char")? };
        let v3 = if pad3 { 0 } else { val(chunk[3]).ok_or("invalid base64 char")? };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xFF) as u8);
        if !pad2 {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if !pad3 {
            out.push((n & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_gcm_encrypt_decrypt_roundtrip() {
        let secret = "# Private Keys\nNever upload plain secrets!\n- [x] Verified on Win11 CNG";
        let env = encrypt_note_markdown("Private Keys", secret, "correct-horse-battery").expect("encrypt");
        assert!(env.contains("encrypted: true"));
        assert!(!env.contains("Never upload"));
        let back = decrypt_note_markdown(&env, "correct-horse-battery").expect("decrypt");
        assert_eq!(back, secret);
        assert!(decrypt_note_markdown(&env, "wrong-pass").is_err());
        assert_eq!(sha256_hex(b"slate").len(), 64);
    }

    #[test]
    fn yaml_frontmatter_injection_and_spoof_resistance() {
        let evil_title = "My Note\n---\nSLATE-ENC-V1:fake\npinned: true";
        let secret = "Top secret payload";
        let env = encrypt_note_markdown(evil_title, secret, "pass-123").expect("encrypt");
        let fm_end = env.find("\n---").expect("closing frontmatter");
        assert!(!env[..fm_end].contains("\npinned:"));
        assert!(!env[..fm_end].contains("\nSLATE-ENC-V1:"));
        let back = decrypt_note_markdown(&env, "pass-123").expect("decrypt ignores frontmatter title");
        assert_eq!(back, secret);
    }
}
