use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, Key, KeyInit as AeadKeyInit, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit as HmacKeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};

type HmacSha256 = Hmac<Sha256>;

/// Serialized handshake hello frame (80 bytes fixed):
/// - `public_key` (32 bytes): ephemeral X25519 public key
/// - `nonce` (16 bytes): random session salt contribution
/// - `mac` (32 bytes): HMAC-SHA256 authenticating peer knowledge of the shared relay token
pub const HANDSHAKE_HELLO_LEN: usize = 32 + 16 + 32;

const CLIENT_MAC_DOMAIN: &[u8] = b"yare-e2e-v1-client-hello";
const AGENT_MAC_DOMAIN: &[u8] = b"yare-e2e-v1-agent-hello";
const INFO_CLIENT_TO_AGENT: &[u8] = b"yare-e2e-v1-key-c2a";
const INFO_AGENT_TO_CLIENT: &[u8] = b"yare-e2e-v1-key-a2c";

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("invalid handshake frame length: expected {HANDSHAKE_HELLO_LEN}, got {0}")]
    InvalidHandshakeLength(usize),
    #[error("handshake authentication failed (mismatched relay token or tampered handshake)")]
    AuthenticationFailed,
    #[error("CSPRNG failure: {0}")]
    RandomFailed(String),
    #[error("encryption failed")]
    EncryptFailed,
    #[error("decryption failed (tampered or out-of-order frame)")]
    DecryptFailed,
    #[error("sequence counter overflow")]
    NonceOverflow,
}

fn fill_random(buf: &mut [u8]) -> Result<(), CryptoError> {
    getrandom::fill(buf).map_err(|e| CryptoError::RandomFailed(e.to_string()))
}

fn compute_client_mac(token: &str, client_pub: &[u8; 32], client_nonce: &[u8; 16]) -> [u8; 32] {
    let mut mac = <HmacSha256 as HmacKeyInit>::new_from_slice(token.as_bytes())
        .expect("HMAC accepts any key size");
    mac.update(CLIENT_MAC_DOMAIN);
    mac.update(client_pub);
    mac.update(client_nonce);
    mac.finalize().into_bytes().into()
}

fn compute_agent_mac(
    token: &str,
    agent_pub: &[u8; 32],
    agent_nonce: &[u8; 16],
    client_pub: &[u8; 32],
    client_nonce: &[u8; 16],
) -> [u8; 32] {
    let mut mac = <HmacSha256 as HmacKeyInit>::new_from_slice(token.as_bytes())
        .expect("HMAC accepts any key size");
    mac.update(AGENT_MAC_DOMAIN);
    mac.update(agent_pub);
    mac.update(agent_nonce);
    mac.update(client_pub);
    mac.update(client_nonce);
    mac.finalize().into_bytes().into()
}

fn pack_hello(pub_key: &[u8; 32], nonce: &[u8; 16], mac: &[u8; 32]) -> [u8; HANDSHAKE_HELLO_LEN] {
    let mut out = [0u8; HANDSHAKE_HELLO_LEN];
    out[0..32].copy_from_slice(pub_key);
    out[32..48].copy_from_slice(nonce);
    out[48..80].copy_from_slice(mac);
    out
}

type UnpackedHello = ([u8; 32], [u8; 16], [u8; 32]);

fn unpack_hello(bytes: &[u8]) -> Result<UnpackedHello, CryptoError> {
    if bytes.len() != HANDSHAKE_HELLO_LEN {
        return Err(CryptoError::InvalidHandshakeLength(bytes.len()));
    }
    let mut pub_key = [0u8; 32];
    let mut nonce = [0u8; 16];
    let mut mac = [0u8; 32];
    pub_key.copy_from_slice(&bytes[0..32]);
    nonce.copy_from_slice(&bytes[32..48]);
    mac.copy_from_slice(&bytes[48..80]);
    Ok((pub_key, nonce, mac))
}

fn derive_directional_ciphers(
    shared_secret: &[u8; 32],
    token: &str,
    client_nonce: &[u8; 16],
    agent_nonce: &[u8; 16],
    is_client: bool,
) -> E2eSession {
    let mut ikm = Vec::with_capacity(32 + token.len());
    ikm.extend_from_slice(shared_secret);
    ikm.extend_from_slice(token.as_bytes());

    let mut salt = [0u8; 32];
    salt[0..16].copy_from_slice(client_nonce);
    salt[16..32].copy_from_slice(agent_nonce);

    let hk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let mut c2a_key = [0u8; 32];
    let mut a2c_key = [0u8; 32];
    hk.expand(INFO_CLIENT_TO_AGENT, &mut c2a_key)
        .expect("32 bytes is valid HKDF output");
    hk.expand(INFO_AGENT_TO_CLIENT, &mut a2c_key)
        .expect("32 bytes is valid HKDF output");

    let (send_key, recv_key) = if is_client {
        (c2a_key, a2c_key)
    } else {
        (a2c_key, c2a_key)
    };

    E2eSession {
        sender: E2eSender {
            cipher: ChaCha20Poly1305::new(&Key::from(send_key)),
            seq: 0,
        },
        receiver: E2eReceiver {
            cipher: ChaCha20Poly1305::new(&Key::from(recv_key)),
            seq: 0,
        },
    }
}

/// Client-side ephemeral X25519 handshake state.
pub struct ClientHandshake {
    secret: StaticSecret,
    public: [u8; 32],
    nonce: [u8; 16],
}

impl ClientHandshake {
    pub fn start(token: &str) -> Result<(Self, Vec<u8>), CryptoError> {
        let mut sk_bytes = [0u8; 32];
        fill_random(&mut sk_bytes)?;
        let secret = StaticSecret::from(sk_bytes);
        let public = PublicKey::from(&secret).to_bytes();
        let mut nonce = [0u8; 16];
        fill_random(&mut nonce)?;

        let mac = compute_client_mac(token, &public, &nonce);
        let hello = pack_hello(&public, &nonce, &mac).to_vec();
        Ok((
            Self {
                secret,
                public,
                nonce,
            },
            hello,
        ))
    }

    pub fn finish(self, token: &str, agent_hello: &[u8]) -> Result<E2eSession, CryptoError> {
        let (agent_pub, agent_nonce, agent_mac) = unpack_hello(agent_hello)?;
        let expected = compute_agent_mac(token, &agent_pub, &agent_nonce, &self.public, &self.nonce);
        if !bool::from(expected.ct_eq(&agent_mac)) {
            return Err(CryptoError::AuthenticationFailed);
        }
        let shared = self.secret.diffie_hellman(&PublicKey::from(agent_pub));
        Ok(derive_directional_ciphers(
            shared.as_bytes(),
            token,
            &self.nonce,
            &agent_nonce,
            true,
        ))
    }
}

/// Agent-side handshake responder (single step: verify ClientHello -> produce AgentHello + session).
pub fn agent_respond_handshake(
    token: &str,
    client_hello: &[u8],
) -> Result<(Vec<u8>, E2eSession), CryptoError> {
    let (client_pub, client_nonce, client_mac) = unpack_hello(client_hello)?;
    let expected = compute_client_mac(token, &client_pub, &client_nonce);
    if !bool::from(expected.ct_eq(&client_mac)) {
        return Err(CryptoError::AuthenticationFailed);
    }

    let mut sk_bytes = [0u8; 32];
    fill_random(&mut sk_bytes)?;
    let secret = StaticSecret::from(sk_bytes);
    let agent_pub = PublicKey::from(&secret).to_bytes();
    let mut agent_nonce = [0u8; 16];
    fill_random(&mut agent_nonce)?;

    let agent_mac = compute_agent_mac(token, &agent_pub, &agent_nonce, &client_pub, &client_nonce);
    let hello = pack_hello(&agent_pub, &agent_nonce, &agent_mac).to_vec();

    let shared = secret.diffie_hellman(&PublicKey::from(client_pub));
    let session = derive_directional_ciphers(
        shared.as_bytes(),
        token,
        &client_nonce,
        &agent_nonce,
        false,
    );
    Ok((hello, session))
}

pub struct E2eSession {
    pub sender: E2eSender,
    pub receiver: E2eReceiver,
}

impl E2eSession {
    pub fn split(self) -> (E2eSender, E2eReceiver) {
        (self.sender, self.receiver)
    }
}

pub struct E2eSender {
    cipher: ChaCha20Poly1305,
    seq: u64,
}

impl E2eSender {
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let seq = self.seq;
        self.seq = self.seq.checked_add(1).ok_or(CryptoError::NonceOverflow)?;
        let nonce = seq_to_nonce(seq);
        self.cipher
            .encrypt(&nonce, plaintext)
            .map_err(|_| CryptoError::EncryptFailed)
    }
}

pub struct E2eReceiver {
    cipher: ChaCha20Poly1305,
    seq: u64,
}

impl E2eReceiver {
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let seq = self.seq;
        self.seq = self.seq.checked_add(1).ok_or(CryptoError::NonceOverflow)?;
        let nonce = seq_to_nonce(seq);
        self.cipher
            .decrypt(&nonce, ciphertext)
            .map_err(|_| CryptoError::DecryptFailed)
    }
}

fn seq_to_nonce(seq: u64) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes[4..12].copy_from_slice(&seq.to_le_bytes());
    Nonce::from(bytes)
}
