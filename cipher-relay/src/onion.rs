//! 2-Hop Oblivious Onion Relaying (`POST /onion`)
//!
//! Allows clients to send messages in <1s without exposing their IP address
//! to the destination (exit) relay, and without exposing the recipient or
//! ciphertext to the entry relay.
//!
//! Flow:
//!   Client --(X25519+AES-GCM for Entry)--> Entry Relay --(plain HTTPS forward)--> Exit Relay (/store)

use std::collections::HashMap;
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use hkdf::Hkdf;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

const ONION_HKDF_INFO: &[u8] = b"cipher-onion-v1";

#[derive(Clone)]
pub struct OnionKeypair {
    secret: StaticSecret,
    public: PublicKey,
}

impl OnionKeypair {
    /// Create from `CIPHER_ONION_SEED` (64 hex chars) or a fresh OS-random keypair.
    pub fn from_env_or_random() -> Self {
        if let Ok(seed_hex) = std::env::var("CIPHER_ONION_SEED") {
            if let Ok(bytes) = hex::decode(seed_hex.trim()) {
                if bytes.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&bytes);
                    let secret = StaticSecret::from(arr);
                    let public = PublicKey::from(&secret);
                    return Self { secret, public };
                }
            }
        }
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    pub fn public_hex(&self) -> String {
        hex::encode(self.public.as_bytes())
    }

    pub fn decrypt_layer(&self, packet: &OnionPacket) -> Result<OnionHopPayload, String> {
        let epk_bytes = hex::decode(packet.ephemeral_pk.trim())
            .map_err(|e| format!("invalid ephemeral_pk hex: {e}"))?;
        if epk_bytes.len() != 32 {
            return Err("ephemeral_pk must be 32 bytes".into());
        }
        let mut epk_arr = [0u8; 32];
        epk_arr.copy_from_slice(&epk_bytes);
        let epk = PublicKey::from(epk_arr);

        let nonce_bytes =
            hex::decode(packet.nonce.trim()).map_err(|e| format!("invalid nonce hex: {e}"))?;
        if nonce_bytes.len() != 12 {
            return Err("nonce must be 12 bytes".into());
        }

        let ct = base64::engine::general_purpose::STANDARD
            .decode(packet.ciphertext.trim())
            .map_err(|e| format!("invalid ciphertext base64: {e}"))?;

        let shared = self.secret.diffie_hellman(&epk);
        let hk = Hkdf::<Sha256>::new(None, shared.as_bytes());
        let mut key = [0u8; 32];
        hk.expand(ONION_HKDF_INFO, &mut key)
            .map_err(|_| "hkdf expand failed".to_string())?;

        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| format!("aes key init failed: {e}"))?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), ct.as_ref())
            .map_err(|_| "onion decryption failed".to_string())?;

        serde_json::from_slice(&plaintext).map_err(|e| format!("invalid inner onion json: {e}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnionPacket {
    pub ephemeral_pk: String,
    pub nonce: String,
    pub ciphertext: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnionHopPayload {
    pub next_hop: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    pub body: serde_json::Value,
}

/// Validate that `next_hop` is a safe relay URL targeting an allowed relay endpoint.
pub fn is_allowed_onion_target(next_hop: &str) -> bool {
    if !crate::discovery::is_safe_mesh_target(next_hop) {
        return false;
    }
    let path = next_hop.split('?').next().unwrap_or(next_hop);
    path.ends_with("/store")
        || path.ends_with("/store/batch")
        || path.ends_with("/fetch")
        || path.ends_with("/onion")
}

/// Forward the decrypted inner request to `next_hop` over a warm HTTP client.
pub async fn forward_onion_hop(
    keypair: &OnionKeypair,
    body_bytes: &[u8],
    http_client: &reqwest::Client,
) -> Result<Vec<u8>, (u16, String)> {
    let packet: OnionPacket = serde_json::from_slice(body_bytes)
        .map_err(|e| (400, format!("invalid onion packet: {e}")))?;
    let hop = keypair
        .decrypt_layer(&packet)
        .map_err(|e| (400, e))?;

    if !is_allowed_onion_target(&hop.next_hop) {
        return Err((403, "disallowed onion next_hop target".into()));
    }

    let mut req = http_client
        .post(&hop.next_hop)
        .timeout(Duration::from_secs(5))
        .header("Content-Type", "application/json");

    for (k, v) in &hop.headers {
        let lower = k.to_ascii_lowercase();
        if lower.starts_with("x-tks-") {
            req = req.header(k.as_str(), v.as_str());
        }
    }

    let resp = req
        .json(&hop.body)
        .send()
        .await
        .map_err(|e| (502, format!("onion forward failed: {e}")))?;

    let status = resp.status().as_u16();
    let resp_bytes = resp
        .bytes()
        .await
        .map_err(|e| (502, format!("onion read response failed: {e}")))?;

    if status >= 400 {
        return Err((
            status,
            String::from_utf8_lossy(&resp_bytes).to_string(),
        ));
    }

    Ok(resp_bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::RngCore;

    #[test]
    fn onion_roundtrip_encrypt_decrypt() {
        let kp = OnionKeypair::from_env_or_random();
        let recipient_pk_bytes = hex::decode(kp.public_hex()).unwrap();
        let mut pk_arr = [0u8; 32];
        pk_arr.copy_from_slice(&recipient_pk_bytes);
        let recipient_pk = PublicKey::from(pk_arr);

        let eph_sk = StaticSecret::random_from_rng(OsRng);
        let eph_pk = PublicKey::from(&eph_sk);
        let shared = eph_sk.diffie_hellman(&recipient_pk);

        let hk = Hkdf::<Sha256>::new(None, shared.as_bytes());
        let mut key = [0u8; 32];
        hk.expand(ONION_HKDF_INFO, &mut key).unwrap();

        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);

        let payload = OnionHopPayload {
            next_hop: "https://relay.tksscan.com/store".into(),
            headers: HashMap::from([("x-tks-ts".into(), "12345".into())]),
            body: serde_json::json!({"recipient_id": "abc", "ciphertext": "xyz"}),
        };
        let pt = serde_json::to_vec(&payload).unwrap();
        let ct = Aes256Gcm::new_from_slice(&key)
            .unwrap()
            .encrypt(Nonce::from_slice(&nonce), pt.as_ref())
            .unwrap();

        let packet = OnionPacket {
            ephemeral_pk: hex::encode(eph_pk.as_bytes()),
            nonce: hex::encode(nonce),
            ciphertext: base64::engine::general_purpose::STANDARD.encode(ct),
        };
        let dec = kp.decrypt_layer(&packet).unwrap();
        assert_eq!(dec.next_hop, "https://relay.tksscan.com/store");
        assert_eq!(dec.body["recipient_id"], "abc");
    }
}
