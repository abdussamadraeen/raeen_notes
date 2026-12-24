package com.slate.notes

import android.util.Base64
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * AES-256-GCM note encryption 100% wire-compatible with Windows Slate `crypto_lock.rs`
 * (`SLATE-ENC-V1:` base64 envelope containing `[salt:16][nonce:12][tag:16][ciphertext]`).
 */
object NoteCrypto {
    private const val PREFIX = "SLATE-ENC-V1:"
    private const val ITERS = 100_000

    private fun deriveKeyAes256(passphrase: String, salt: ByteArray): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(passphrase.toByteArray(Charsets.UTF_8), "HmacSHA256"))
        val block = ByteArray(salt.size + 4)
        System.arraycopy(salt, 0, block, 0, salt.size)
        block[salt.size + 3] = 1
        var u = mac.doFinal(block)
        val key = u.copyOf()
        for (i in 1 until ITERS) {
            u = mac.doFinal(u)
            for (j in 0 until 32) {
                key[j] = (key[j].toInt() xor u[j].toInt()).toByte()
            }
        }
        return key
    }

    fun encryptNote(title: String, plaintext: String, passphrase: String): String {
        require(passphrase.isNotEmpty()) { "Passphrase cannot be empty" }
        val rng = SecureRandom()
        val salt = ByteArray(16).also { rng.nextBytes(it) }
        val nonce = ByteArray(12).also { rng.nextBytes(it) }
        val key = deriveKeyAes256(passphrase, salt)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, nonce))
        val ctWithTag = cipher.doFinal(plaintext.toByteArray(Charsets.UTF_8))
        val ctLen = ctWithTag.size - 16
        val payload = ByteArray(16 + 12 + 16 + ctLen)
        System.arraycopy(salt, 0, payload, 0, 16)
        System.arraycopy(nonce, 0, payload, 16, 12)
        // Windows envelope places tag immediately before ciphertext: [salt][nonce][tag][ct].
        System.arraycopy(ctWithTag, ctLen, payload, 28, 16)
        System.arraycopy(ctWithTag, 0, payload, 44, ctLen)
        val b64 = Base64.encodeToString(payload, Base64.NO_WRAP)
        val cleanTitle = title.trim().ifEmpty { "Locked Note" }
        return "---\ntitle: $cleanTitle\nencrypted: true\ncipher: aes-256-gcm\n---\n\n$PREFIX$b64\n"
    }

    fun decryptNote(rawMd: String, passphrase: String): String {
        val raw = rawMd.removePrefix("\uFEFF")
        val idx = raw.indexOf(PREFIX)
        require(idx >= 0) { "Note is not encrypted in SLATE-ENC-V1 format" }
        val b64 = raw.substring(idx + PREFIX.length).takeWhile { !it.isWhitespace() }
        val bytes = Base64.decode(b64, Base64.DEFAULT)
        require(bytes.size >= 44) { "Encrypted payload is truncated" }
        val salt = bytes.copyOfRange(0, 16)
        val nonce = bytes.copyOfRange(16, 28)
        val tag = bytes.copyOfRange(28, 44)
        val ctLen = bytes.size - 44
        val ctWithTag = ByteArray(ctLen + 16)
        System.arraycopy(bytes, 44, ctWithTag, 0, ctLen)
        System.arraycopy(tag, 0, ctWithTag, ctLen, 16)
        val key = deriveKeyAes256(passphrase, salt)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, nonce))
        return String(cipher.doFinal(ctWithTag), Charsets.UTF_8)
    }
}
