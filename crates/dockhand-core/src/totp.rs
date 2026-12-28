use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};

type HmacSha1 = Hmac<Sha1>;

pub const TOTP_PERIOD_SECS: u64 = 30;
pub const TOTP_DIGITS: u32 = 6;

/// Encodes raw random bytes (recommend 20 bytes) as unpadded Base32 secret.
pub fn encode_secret(raw: &[u8]) -> String {
    BASE32_NOPAD.encode(raw)
}

/// Builds a standard `otpauth://` URI compatible with Google Authenticator, Authy, 1Password, Bitwarden.
pub fn build_otpauth_uri(issuer: &str, account: &str, secret_base32: &str) -> String {
    let enc_issuer = percent_encode(issuer);
    let enc_account = percent_encode(account);
    format!(
        "otpauth://totp/{enc_issuer}:{enc_account}?secret={secret_base32}&issuer={enc_issuer}&algorithm=SHA1&digits={TOTP_DIGITS}&period={TOTP_PERIOD_SECS}"
    )
}

/// Computes the 6-digit RFC 6238 TOTP code for a given UNIX timestamp in seconds.
pub fn compute_totp(secret_base32: &str, unix_secs: u64) -> Option<String> {
    let secret = BASE32_NOPAD
        .decode(secret_base32.trim().to_ascii_uppercase().as_bytes())
        .ok()?;
    let counter = unix_secs / TOTP_PERIOD_SECS;
    let mut mac = HmacSha1::new_from_slice(&secret).ok()?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();

    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let bin = ((digest[offset] as u32 & 0x7f) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    let otp = bin % 10u32.pow(TOTP_DIGITS);
    Some(format!("{otp:0width$}", width = TOTP_DIGITS as usize))
}

/// Verifies a user-supplied TOTP code allowing ±1 time-step drift (90s window).
pub fn verify_totp(secret_base32: &str, code: &str, unix_secs: u64) -> bool {
    let clean = code.trim().replace([' ', '-'], "");
    if clean.len() != TOTP_DIGITS as usize || !clean.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    for delta in [-1i64, 0, 1] {
        let ts = if delta < 0 {
            unix_secs.saturating_sub(TOTP_PERIOD_SECS)
        } else if delta > 0 {
            unix_secs.saturating_add(TOTP_PERIOD_SECS)
        } else {
            unix_secs
        };
        if let Some(expected) = compute_totp(secret_base32, ts) {
            if constant_time_eq(expected.as_bytes(), clean.as_bytes()) {
                return true;
            }
        }
    }
    false
}

/// SHA-256 hashes a recovery code for storage (never persist recovery codes in plaintext).
pub fn hash_recovery_code(code: &str) -> String {
    let normalized = code.trim().to_ascii_lowercase().replace('-', "");
    let mut h = Sha256::new();
    h.update(normalized.as_bytes());
    format!("{:x}", h.finalize())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_known_vector_and_skew() {
        // RFC 6238 SHA1 secret "12345678901234567890"
        let secret = encode_secret(b"12345678901234567890");
        assert_eq!(compute_totp(&secret, 59).as_deref(), Some("287082"));
        assert!(verify_totp(&secret, "287082", 59));
        assert!(verify_totp(&secret, "287082", 89)); // +1 step skew
        assert!(!verify_totp(&secret, "000000", 59));
    }

    #[test]
    fn otpauth_uri_format() {
        let uri = build_otpauth_uri("Dockhand", "admin", "JBSWY3DPEHPK3PXP");
        assert!(uri.starts_with("otpauth://totp/Dockhand:admin?secret=JBSWY3DPEHPK3PXP"));
    }
}
