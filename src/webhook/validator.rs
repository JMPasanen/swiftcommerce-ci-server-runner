//! GitHub webhook signature validation.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::debug;

type HmacSha256 = Hmac<Sha256>;

/// Validate the GitHub webhook signature.
///
/// GitHub sends the signature in the `x-hub-signature-256` header.
/// Format: `sha256=<hex_signature>`
pub fn validate_signature(secret: &str, payload: &[u8], signature: &str) -> Result<(), String> {
    if secret.is_empty() {
        return Err("Webhook secret is not configured".to_string());
    }

    let expected = format!("sha256={}", compute_signature(secret, payload));

    // Use constant-time comparison to prevent timing attacks
    if !compare_signatures(&expected, signature) {
        return Err("Invalid webhook signature".to_string());
    }

    debug!("Webhook signature validated successfully");
    Ok(())
}

/// Validate the webhook timestamp to prevent replay attacks.
/// GitHub webhooks are valid for 5 minutes.
pub fn validate_timestamp(timestamp_header: &str) -> Result<(), String> {
    let timestamp: u64 = timestamp_header
        .parse()
        .map_err(|_| "Invalid timestamp header")?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let diff = now.saturating_sub(timestamp);
    if diff > 300 {
        // 5 minutes
        return Err(format!(
            "Webhook timestamp is {} seconds old, max allowed is 300",
            diff
        ));
    }

    Ok(())
}

fn compute_signature(secret: &str, payload: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC can take any key size");
    mac.update(payload);
    let result = mac.finalize();
    hex::encode(result.into_bytes())
}

/// Constant-time string comparison
fn compare_signatures(expected: &str, actual: &str) -> bool {
    if expected.len() != actual.len() {
        return false;
    }

    let mut result = 0u8;
    for (a, b) in expected.bytes().zip(actual.bytes()) {
        result |= a ^ b;
    }
    result == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_signature_valid() {
        let secret = "my-secret";
        let payload = b"test payload";
        let expected_sig = format!("sha256={}", compute_signature(secret, payload));
        assert!(validate_signature(secret, payload, &expected_sig).is_ok());
    }

    #[test]
    fn test_validate_signature_invalid() {
        let secret = "my-secret";
        let payload = b"test payload";
        assert!(validate_signature(secret, payload, "sha256=invalid").is_err());
    }

    #[test]
    fn test_validate_signature_rejects_empty_secret() {
        let payload = b"test payload";
        assert!(validate_signature("", payload, "sha256=anything").is_err());
    }

    #[test]
    fn test_validate_timestamp_valid() {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(validate_timestamp(&now.to_string()).is_ok());
    }

    #[test]
    fn test_validate_timestamp_too_old() {
        let old_timestamp = (SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs())
        .saturating_sub(600);
        assert!(validate_timestamp(&old_timestamp.to_string()).is_err());
    }
}
