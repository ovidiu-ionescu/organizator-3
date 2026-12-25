//! Pieces of account recovery shared by the handlers: token generation and hashing, token
//! shape validation, and email address normalization.
//!
//! Tokens are 256 random bits from the operating system's CSPRNG, encoded as unpadded
//! URL-safe base64 (43 characters). The database stores only their SHA-256 digest, so a
//! database read does not hand out a usable reset link. The digest is not salted; it does
//! not need to be: the input has 256 bits of entropy, so there is nothing to dictionary or
//! brute-force offline.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// Password reset links live for fifteen minutes. Long enough to open the mail and type a
/// password; short enough that an old message in an inbox is not a standing key.
pub const PASSWORD_RESET_TTL_SECONDS: i64 = 15 * 60;

/// Email verification links live for a day: people verify when they get to it.
pub const EMAIL_VERIFY_TTL_SECONDS: i64 = 24 * 60 * 60;

/// Minimum time between two tokens of the same purpose for one account. It is enforced in the
/// database so that it holds across processes and restarts, and stops one account (or one
/// guessed-at address) from being flooded even from many source addresses.
pub const TOKEN_COOLDOWN_SECONDS: i64 = 60;

/// The token bytes before encoding: 32 bytes = 256 bits.
const TOKEN_BYTES: usize = 32;
/// Unpadded base64url of 32 bytes is 43 characters.
const TOKEN_CHARS: usize = 43;

/// A fresh, unguessable token.
pub fn generate_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("could not read random bytes from the operating system");
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The value stored in `account_tokens.token_hash`.
pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Whether `token` has the exact shape `generate_token` produces. Checking before hashing and
/// querying keeps garbage and oversized input away from the database.
pub fn token_is_well_formed(token: &str) -> bool {
    if token.len() != TOKEN_CHARS {
        return false;
    }
    match URL_SAFE_NO_PAD.decode(token) {
        Ok(bytes) => bytes.len() == TOKEN_BYTES,
        Err(_) => false,
    }
}

/// A trimmed, lower-cased email address, or the reason it cannot be used.
///
/// The check is deliberately modest — one `@`, a plausible local part and domain, no
/// whitespace or control characters (so nothing can end an SMTP header). Deliverability is
/// proved by the verification link, not by a regex.
pub fn normalize_email(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter an email address".to_string());
    }
    if trimmed.chars().count() > 254 {
        return Err("That email address is too long".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';' | '"'))
    {
        return Err("That is not a valid email address".to_string());
    }

    let mut parts = trimmed.split('@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    if parts.next().is_some()
        || local.is_empty()
        || local.chars().count() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
    {
        return Err("That is not a valid email address".to_string());
    }
    if domain.is_empty()
        || domain.len() > 253
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
    {
        return Err("That is not a valid email address".to_string());
    }

    Ok(trimmed.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_have_the_expected_shape_and_do_not_repeat() {
        let first = generate_token();
        let second = generate_token();
        assert!(token_is_well_formed(&first));
        assert!(token_is_well_formed(&second));
        assert_ne!(first, second);
        assert_eq!(token_hash(&first).len(), 32);
        assert_ne!(token_hash(&first), token_hash(&second));
    }

    #[test]
    fn malformed_tokens_are_rejected() {
        assert!(!token_is_well_formed(""));
        assert!(!token_is_well_formed("short"));
        assert!(!token_is_well_formed(&"a".repeat(TOKEN_CHARS)));
        assert!(!token_is_well_formed(&format!("{}=", &generate_token()[..TOKEN_CHARS - 1])));
        assert!(!token_is_well_formed(&format!("{}!", &generate_token()[..TOKEN_CHARS - 1])));
    }

    #[test]
    fn emails_are_normalized_and_validated() {
        assert_eq!(
            normalize_email("  Alice.Example+tag@Example.ORG  ").unwrap(),
            "alice.example+tag@example.org"
        );
        for bad in [
            "",
            "   ",
            "no-at-sign",
            "two@@example.org",
            "a@b@example.org",
            "a b@example.org",
            "a@example",
            "@example.org",
            "a@.example.org",
            "a@example..org",
            "a@-example.org",
            "a@example.org\r\nBcc: x@example.org",
            "<a@example.org>",
        ] {
            assert!(normalize_email(bad).is_err(), "should reject {bad:?}");
        }
    }
}
