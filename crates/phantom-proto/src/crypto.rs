use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Nonce,
};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("encryption failed")]
    EncryptionFailed,
    #[error("decryption failed or authentication tag mismatch")]
    DecryptionFailed,
    #[error("replayed or out-of-window packet counter: {0}")]
    ReplayDetected(u64),
    #[error("invalid key length")]
    InvalidKeyLength,
}

/// Ephemeral or static X25519 keypair for tunnel session establishment.
pub struct KeyPair {
    pub secret: StaticSecret,
    pub public: PublicKey,
}

impl KeyPair {
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    pub fn from_secret_bytes(bytes: [u8; 32]) -> Self {
        let secret = StaticSecret::from(bytes);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    pub fn derive_session_keys(&self, peer_public: &[u8; 32], is_initiator: bool) -> SessionKeys {
        let peer_pk = PublicKey::from(*peer_public);
        let shared = self.secret.diffie_hellman(&peer_pk);

        let mut tx_hasher = Sha256::new();
        let mut rx_hasher = Sha256::new();

        if is_initiator {
            tx_hasher.update(b"phantom-tunnel-v1-init-to-resp");
            rx_hasher.update(b"phantom-tunnel-v1-resp-to-init");
        } else {
            tx_hasher.update(b"phantom-tunnel-v1-resp-to-init");
            rx_hasher.update(b"phantom-tunnel-v1-init-to-resp");
        }

        tx_hasher.update(shared.as_bytes());
        rx_hasher.update(shared.as_bytes());

        let tx_key: [u8; 32] = tx_hasher.finalize().into();
        let rx_key: [u8; 32] = rx_hasher.finalize().into();

        SessionKeys { tx_key, rx_key }
    }
}

#[derive(Clone)]
pub struct SessionKeys {
    pub tx_key: [u8; 32],
    pub rx_key: [u8; 32],
}

/// Sliding 64-packet replay window to prevent replay attacks on UDP tunnels.
#[derive(Debug, Clone)]
pub struct ReplayWindow {
    highest_seq: u64,
    bitmap: u64,
    initialized: bool,
}

impl ReplayWindow {
    pub fn new() -> Self {
        Self {
            highest_seq: 0,
            bitmap: 0,
            initialized: false,
        }
    }

    /// Checks and records `seq`. Returns `Ok(())` if fresh, `Err(ReplayDetected)` if duplicate or too old.
    pub fn check_and_update(&mut self, seq: u64) -> Result<(), CryptoError> {
        if !self.initialized {
            self.initialized = true;
            self.highest_seq = seq;
            self.bitmap = 1;
            return Ok(());
        }

        if seq > self.highest_seq {
            let shift = seq - self.highest_seq;
            if shift >= 64 {
                self.bitmap = 1;
            } else {
                self.bitmap = (self.bitmap << shift) | 1;
            }
            self.highest_seq = seq;
            Ok(())
        } else {
            let diff = self.highest_seq - seq;
            if diff >= 64 {
                return Err(CryptoError::ReplayDetected(seq));
            }
            let mask = 1u64 << diff;
            if (self.bitmap & mask) != 0 {
                return Err(CryptoError::ReplayDetected(seq));
            }
            self.bitmap |= mask;
            Ok(())
        }
    }
}

impl Default for ReplayWindow {
    fn default() -> Self {
        Self::new()
    }
}

/// AEAD cipher state for one direction of a tunnel session.
pub struct TunnelCipher {
    tx: ChaCha20Poly1305,
    rx: ChaCha20Poly1305,
    tx_counter: u64,
    replay: ReplayWindow,
}

impl TunnelCipher {
    pub fn new(keys: &SessionKeys) -> Self {
        Self {
            tx: ChaCha20Poly1305::new((&keys.tx_key).into()),
            rx: ChaCha20Poly1305::new((&keys.rx_key).into()),
            tx_counter: 1,
            replay: ReplayWindow::new(),
        }
    }

    fn build_nonce(counter: u64) -> Nonce {
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[4..12].copy_from_slice(&counter.to_le_bytes());
        *Nonce::from_slice(&nonce_bytes)
    }

    /// Encrypts `plaintext` with `aad` (associated header bytes) and returns `(counter, ciphertext)`.
    pub fn encrypt(&mut self, aad: &[u8], plaintext: &[u8]) -> Result<(u64, Vec<u8>), CryptoError> {
        let counter = self.tx_counter;
        self.tx_counter = self.tx_counter.wrapping_add(1);
        let nonce = Self::build_nonce(counter);
        let ciphertext = self
            .tx
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| CryptoError::EncryptionFailed)?;
        Ok((counter, ciphertext))
    }

    /// Decrypts `ciphertext` using `counter` and `aad`, verifying authenticity and replay protection.
    pub fn decrypt(
        &mut self,
        counter: u64,
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        self.replay.check_and_update(counter)?;
        let nonce = Self::build_nonce(counter);
        self.rx
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .map_err(|_| CryptoError::DecryptionFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_exchange_and_aead_roundtrip() {
        let client_kp = KeyPair::generate();
        let server_kp = KeyPair::generate();

        let client_keys = client_kp.derive_session_keys(server_kp.public.as_bytes(), true);
        let server_keys = server_kp.derive_session_keys(client_kp.public.as_bytes(), false);

        let mut client_cipher = TunnelCipher::new(&client_keys);
        let mut server_cipher = TunnelCipher::new(&server_keys);

        let aad = b"hdr-1234";
        let msg = b"game-packet-payload";
        let (ctr, ct) = client_cipher.encrypt(aad, msg).unwrap();
        let pt = server_cipher.decrypt(ctr, aad, &ct).unwrap();
        assert_eq!(pt, msg);

        // Replay must fail
        assert!(matches!(
            server_cipher.decrypt(ctr, aad, &ct),
            Err(CryptoError::ReplayDetected(_))
        ));

        // Server -> Client direction
        let (ctr2, ct2) = server_cipher.encrypt(aad, b"server-ack").unwrap();
        let pt2 = client_cipher.decrypt(ctr2, aad, &ct2).unwrap();
        assert_eq!(pt2, b"server-ack");
    }

    #[test]
    fn replay_window_out_of_order_within_window() {
        let mut rw = ReplayWindow::new();
        assert!(rw.check_and_update(10).is_ok());
        assert!(rw.check_and_update(8).is_ok());
        assert!(rw.check_and_update(9).is_ok());
        assert!(rw.check_and_update(8).is_err());
        assert!(rw.check_and_update(100).is_ok());
        assert!(rw.check_and_update(10).is_err()); // too old (> 64 behind 100)
    }
}
