//! Web Push: the VAPID signing key, payload encryption and the POST to the push service.
//!
//! The payload is encrypted end to end to the browser subscription, so the push service (FCM on
//! Android) carries bytes it cannot read. The notification still appears on the lock screen,
//! like the page's own notification does; that is the user's choice of the `web` preference.
//!
//! The VAPID key pair is generated once and kept in `chat_push_config`, because browser
//! subscriptions are bound to the public key: a new key on every start would mean no device
//! ever received a push again.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use web_push::{
    ContentEncoding, PartialVapidSignatureBuilder, SubscriptionInfo, VapidSignatureBuilder,
    WebPushMessage, WebPushMessageBuilder,
};

use crate::store::PushTarget;

/// The signing material every push shares. `signer` is the parsed key; cloning it per message is
/// cheaper than parsing the PEM again.
#[derive(Clone)]
pub struct VapidKeys {
    pub public_key: String,
    pub subject: String,
    signer: PartialVapidSignatureBuilder,
}

#[derive(Debug)]
pub enum PushError {
    /// The push service said the subscription is gone; the row can be forgotten.
    Expired,
    Other(String),
}

/// Load the stored VAPID private key, or generate and store one on the first start.
pub async fn load_or_create_keys(
    pool: &deadpool_postgres::Pool,
    subject: &str,
) -> Result<VapidKeys, String> {
    let client = pool.get().await.map_err(|error| error.to_string())?;
    let existing = client
        .query_opt("SELECT private_key_pem FROM chat_push_config WHERE id", &[])
        .await
        .map_err(|error| error.to_string())?;

    let private_key_pem = match existing {
        Some(row) => row.get::<_, String>(0),
        None => {
            let pem = generate_private_key_pem()?;
            client
                .execute(
                    "INSERT INTO chat_push_config (private_key_pem) VALUES ($1)
                     ON CONFLICT (id) DO NOTHING",
                    &[&pem],
                )
                .await
                .map_err(|error| error.to_string())?;
            // Another instance may have won the race; use whatever the row holds.
            let row = client
                .query_one("SELECT private_key_pem FROM chat_push_config WHERE id", &[])
                .await
                .map_err(|error| error.to_string())?;
            row.get(0)
        }
    };

    let signer = VapidSignatureBuilder::from_pem_no_sub(private_key_pem.as_bytes())
        .map_err(|error| format!("the stored VAPID key is not usable: {error:?}"))?;
    let public_key = URL_SAFE_NO_PAD.encode(signer.get_public_key());
    Ok(VapidKeys {
        public_key,
        subject: subject.to_string(),
        signer,
    })
}

fn generate_private_key_pem() -> Result<String, String> {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .map_err(|_| "could not generate a VAPID key".to_string())?;
    Ok(pem_wrap("PRIVATE KEY", pkcs8.as_ref()))
}

/// The private key in the PEM shape the web-push parser accepts.
fn pem_wrap(tag: &str, der: &[u8]) -> String {
    let encoded = STANDARD.encode(der);
    let mut pem = format!("-----BEGIN {tag}-----\n");
    for chunk in encoded.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(chunk).expect("base64 is ASCII"));
        pem.push('\n');
    }
    pem.push_str(&format!("-----END {tag}-----\n"));
    pem
}

/// Encrypt and sign one payload for one subscription. No network here, so it is testable.
pub fn build_message(
    keys: &VapidKeys,
    target: &PushTarget,
    payload: &str,
) -> Result<WebPushMessage, PushError> {
    let subscription = SubscriptionInfo::new(&target.endpoint, &target.p256dh, &target.auth);
    let mut signature = keys.signer.clone().add_sub_info(&subscription);
    signature.add_claim("sub", keys.subject.clone());
    let signature = signature
        .build()
        .map_err(|error| PushError::Other(format!("could not sign the push: {error:?}")))?;

    let mut builder = WebPushMessageBuilder::new(&subscription);
    builder.set_payload(ContentEncoding::Aes128Gcm, payload.as_bytes());
    builder.set_vapid_signature(signature);
    // An hour is enough for a phone that is briefly offline; a stale notice is not worth more.
    builder.set_ttl(3600);
    builder
        .build()
        .map_err(|error| PushError::Other(format!("could not encrypt the push: {error:?}")))
}

/// Send one already-built message through the push service.
pub async fn send(
    client: &reqwest::Client,
    keys: &VapidKeys,
    target: &PushTarget,
    payload: &str,
) -> Result<(), PushError> {
    let message = build_message(keys, target, payload)?;
    let mut request = client
        .post(message.endpoint.to_string())
        .header("TTL", message.ttl.to_string());
    if let Some(urgency) = message.urgency {
        request = request.header("Urgency", urgency.to_string());
    }
    if let Some(topic) = message.topic {
        request = request.header("Topic", topic);
    }
    if let Some(payload) = message.payload {
        request = request
            .header("Content-Encoding", payload.content_encoding.to_str())
            .header("Content-Type", "application/octet-stream")
            .body(payload.content);
        for (name, value) in payload.crypto_headers {
            request = request.header(name, value);
        }
    }

    let response = request
        .send()
        .await
        .map_err(|error| PushError::Other(error.to_string()))?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        404 | 410 => Err(PushError::Expired),
        401 | 403 => Err(PushError::Other(
            "the push service refused the VAPID signature".to_string(),
        )),
        status => Err(PushError::Other(format!(
            "the push service answered {status}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::agreement::{ECDH_P256, EphemeralPrivateKey};
    use ring::rand::SecureRandom;

    fn test_keys() -> VapidKeys {
        let pem = generate_private_key_pem().unwrap();
        let signer = VapidSignatureBuilder::from_pem_no_sub(pem.as_bytes()).unwrap();
        let public_key = URL_SAFE_NO_PAD.encode(signer.get_public_key());
        VapidKeys {
            public_key,
            subject: "mailto:chat@example.test".to_string(),
            signer,
        }
    }

    fn test_target() -> PushTarget {
        let rng = SystemRandom::new();
        let private = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let public = private.compute_public_key().unwrap();
        let mut auth = [0u8; 16];
        rng.fill(&mut auth).unwrap();
        PushTarget {
            username: "bob".to_string(),
            endpoint: "https://push.example.test/send/abc".to_string(),
            p256dh: URL_SAFE_NO_PAD.encode(public.as_ref()),
            auth: URL_SAFE_NO_PAD.encode(auth),
        }
    }

    #[test]
    fn a_payload_is_encrypted_and_signed() {
        let message = build_message(&test_keys(), &test_target(), r#"{"title":"hi"}"#).unwrap();
        let payload = message.payload.expect("a payload was set");
        assert!(!payload.content.is_empty());
        assert!(
            payload
                .crypto_headers
                .iter()
                .any(|(name, _)| *name == "Authorization")
        );
    }

    #[test]
    fn the_public_key_is_a_p256_point() {
        let keys = test_keys();
        let bytes = URL_SAFE_NO_PAD.decode(keys.public_key.as_bytes()).unwrap();
        assert_eq!(bytes.len(), 65);
        assert_eq!(bytes[0], 0x04);
    }
}
