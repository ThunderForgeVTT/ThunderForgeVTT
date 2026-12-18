//! Sealing the credentials people bring for other services (ADR-125 section 2).
//!
//! A port, [`SecretSealer`], and a stopgap adapter, [`StopgapSealer`].
//!
//! TODO(shared): envelope-secrets. The shared `mbr-seal` crate is the real
//! implementation (XChaCha20-Poly1305, the `MS1` format, `RecordBinding`,
//! rewrap). Its `seal_secret`/`open_secret` arrive with shared spec 021, which
//! is not tagged yet, and this project never depends on a branch. When the
//! tag lands, an `mbr-seal` adapter replaces [`StopgapSealer`] with
//! `RecordBinding { table, id: kind, tenant: Some(&user_id), schema_version: 1 }`.
//! Values the stopgap sealed are re-entered by their owners, never converted.
//!
//! The stopgap is envelope encryption with the `aes-gcm` this crate already
//! uses: a random data key per value encrypts it, the master key wraps the
//! data key, and the binding is the associated data of both, so a blob moved
//! to another row fails as [`SealError::Tampered`]. `crypto.rs` (`v1`) is
//! untouched; this is a different thing with its own prefix.
//!
//! Blob layout: `tfs0` | key version (u32, big-endian) | wrap nonce (12) |
//! wrapped data key (48) | value nonce (12) | ciphertext and tag.

use std::collections::BTreeMap;
use std::fmt;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use rand::RngExt as _;
pub use secrecy::SecretString;
use secrecy::{ExposeSecret as _, SecretBox};
use uuid::Uuid;

/// Where a sealed value lives: it opens only there.
#[derive(Debug, Clone, Copy)]
pub struct Binding<'a> {
    pub table: &'a str,
    pub kind: &'a str,
    pub user_id: Uuid,
}

impl Binding<'_> {
    /// For `user_credentials`, the one table that holds them (ADR-125 section 3).
    pub fn credential(kind: &str, user_id: Uuid) -> Binding<'_> {
        Binding {
            table: "user_credentials",
            kind,
            user_id,
        }
    }

    fn aad(&self) -> Vec<u8> {
        format!("{}|{}|{}|1", self.table, self.kind, self.user_id).into_bytes()
    }
}

/// Why a value could not be sealed or opened. Never carries the value or a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealError {
    /// Not a blob this sealer wrote.
    Malformed,
    /// Sealed under a master key version this server does not hold.
    UnknownKeyVersion(u32),
    /// The bytes or the binding do not match what was sealed.
    Tampered,
    /// Encryption itself failed.
    Failed,
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SealError::Malformed => f.write_str("not a sealed credential"),
            SealError::UnknownKeyVersion(v) => write!(f, "sealed under unknown key version {v}"),
            SealError::Tampered => f.write_str("sealed credential does not match its place"),
            SealError::Failed => f.write_str("sealing failed"),
        }
    }
}

impl std::error::Error for SealError {}

/// Seals and opens credentials. One per process, built at start-up.
pub trait SecretSealer: Send + Sync + fmt::Debug {
    fn seal(&self, binding: &Binding<'_>, value: &SecretString) -> Result<Vec<u8>, SealError>;
    fn open(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<SecretString, SealError>;
    /// The master key version a blob was sealed under.
    fn key_version(&self, blob: &[u8]) -> Result<u32, SealError>;
    /// The version new values are sealed under.
    fn primary_version(&self) -> u32;
    /// Re-wrap a blob's data key under the primary version. The value is
    /// never re-encrypted.
    fn rewrap(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<Vec<u8>, SealError>;
}

/// The master keys: the primary and any older versions still held.
pub struct MasterKeys {
    pub(crate) primary: u32,
    keys: BTreeMap<u32, SecretBox<[u8; 32]>>,
}

impl fmt::Debug for MasterKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MasterKeys")
            .field("primary", &self.primary)
            .field("versions", &self.keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

fn decode_hex(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

impl MasterKeys {
    /// Read from the environment, as `mbr-seal`'s `KeyRing::from_env` does:
    /// `MASTER_KEY` (64 hex characters), `MASTER_KEY_FILE` or
    /// `MASTER_KEY_BASE64`; `MASTER_KEY_VERSION` (default 1); older keys as
    /// `MASTER_KEY_V<n>`. `Ok(None)` when none is set.
    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let primary_key = if let Some(hex) = get("MASTER_KEY") {
            decode_hex(&hex).ok_or("MASTER_KEY must be 64 hex characters")?
        } else if let Some(path) = get("MASTER_KEY_FILE") {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("MASTER_KEY_FILE could not be read: {}", e.kind()))?;
            decode_hex(&text).ok_or("MASTER_KEY_FILE must hold 64 hex characters")?
        } else if let Some(b64) = get("MASTER_KEY_BASE64") {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|_| "MASTER_KEY_BASE64 is not base64")?;
            <[u8; 32]>::try_from(bytes.as_slice())
                .map_err(|_| "MASTER_KEY_BASE64 must decode to 32 bytes")?
        } else {
            return Ok(None);
        };
        let primary = match get("MASTER_KEY_VERSION") {
            Some(v) => v
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or("MASTER_KEY_VERSION must be a positive whole number")?,
            None => 1,
        };
        let mut keys = BTreeMap::new();
        keys.insert(primary, SecretBox::new(Box::new(primary_key)));
        for older in 1..primary {
            if let Some(hex) = get(&format!("MASTER_KEY_V{older}")) {
                let key = decode_hex(&hex)
                    .ok_or_else(|| format!("MASTER_KEY_V{older} must be 64 hex characters"))?;
                keys.insert(older, SecretBox::new(Box::new(key)));
            }
        }
        Ok(Some(Self { primary, keys }))
    }

    fn key(&self, version: u32) -> Result<&[u8; 32], SealError> {
        self.keys
            .get(&version)
            .map(|k| k.expose_secret())
            .ok_or(SealError::UnknownKeyVersion(version))
    }
}

const MAGIC: &[u8; 4] = b"tfs0";
const NONCE: usize = 12;
const WRAPPED: usize = 32 + 16;
/// Magic and key version.
pub(crate) const HEADER_LEN: usize = 8;
/// Where the value's nonce and ciphertext begin: what a rewrap leaves alone.
pub(crate) const BODY_START: usize = HEADER_LEN + NONCE + WRAPPED;

/// The stopgap: AES-256-GCM envelope encryption (module docs).
#[derive(Debug)]
pub struct StopgapSealer {
    keys: MasterKeys,
}

fn cipher(key: &[u8; 32]) -> Aes256Gcm {
    Aes256Gcm::new_from_slice(key).expect("a 32-byte key")
}

fn nonce() -> [u8; NONCE] {
    let mut n = [0u8; NONCE];
    rand::rng().fill(&mut n);
    n
}

struct Parts<'a> {
    version: u32,
    wrap_nonce: &'a [u8],
    wrapped: &'a [u8],
    body: &'a [u8],
}

fn parse(blob: &[u8]) -> Result<Parts<'_>, SealError> {
    if blob.len() < BODY_START + NONCE + 16 || &blob[..4] != MAGIC {
        return Err(SealError::Malformed);
    }
    let version = u32::from_be_bytes(blob[4..8].try_into().map_err(|_| SealError::Malformed)?);
    Ok(Parts {
        version,
        wrap_nonce: &blob[HEADER_LEN..HEADER_LEN + NONCE],
        wrapped: &blob[HEADER_LEN + NONCE..BODY_START],
        body: &blob[BODY_START..],
    })
}

impl StopgapSealer {
    pub fn new(keys: MasterKeys) -> Self {
        Self { keys }
    }

    fn wrap(&self, version: u32, dek: &[u8; 32], aad: &[u8]) -> Result<Vec<u8>, SealError> {
        let n = nonce();
        let wrapped = cipher(self.keys.key(version)?)
            .encrypt(&Nonce::from(n), Payload { msg: dek, aad })
            .map_err(|_| SealError::Failed)?;
        let mut out = Vec::with_capacity(BODY_START);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&version.to_be_bytes());
        out.extend_from_slice(&n);
        out.extend_from_slice(&wrapped);
        Ok(out)
    }

    fn unwrap_dek(&self, parts: &Parts<'_>, aad: &[u8]) -> Result<SecretBox<[u8; 32]>, SealError> {
        let n: [u8; NONCE] = parts
            .wrap_nonce
            .try_into()
            .map_err(|_| SealError::Malformed)?;
        let dek = cipher(self.keys.key(parts.version)?)
            .decrypt(
                &Nonce::from(n),
                Payload {
                    msg: parts.wrapped,
                    aad,
                },
            )
            .map_err(|_| SealError::Tampered)?;
        let dek: [u8; 32] = dek.as_slice().try_into().map_err(|_| SealError::Tampered)?;
        Ok(SecretBox::new(Box::new(dek)))
    }
}

impl SecretSealer for StopgapSealer {
    fn seal(&self, binding: &Binding<'_>, value: &SecretString) -> Result<Vec<u8>, SealError> {
        let aad = binding.aad();
        let mut dek = [0u8; 32];
        rand::rng().fill(&mut dek);
        let dek = SecretBox::new(Box::new(dek));
        let mut out = self.wrap(self.keys.primary, dek.expose_secret(), &aad)?;
        let n = nonce();
        let ct = cipher(dek.expose_secret())
            .encrypt(
                &Nonce::from(n),
                Payload {
                    msg: value.expose_secret().as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| SealError::Failed)?;
        out.extend_from_slice(&n);
        out.extend_from_slice(&ct);
        Ok(out)
    }

    fn open(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<SecretString, SealError> {
        let aad = binding.aad();
        let parts = parse(blob)?;
        let dek = self.unwrap_dek(&parts, &aad)?;
        let (n, ct) = parts.body.split_at(NONCE);
        let n: [u8; NONCE] = n.try_into().map_err(|_| SealError::Malformed)?;
        let plain = cipher(dek.expose_secret())
            .decrypt(&Nonce::from(n), Payload { msg: ct, aad: &aad })
            .map_err(|_| SealError::Tampered)?;
        let text = String::from_utf8(plain).map_err(|_| SealError::Tampered)?;
        Ok(SecretString::from(text))
    }

    fn key_version(&self, blob: &[u8]) -> Result<u32, SealError> {
        Ok(parse(blob)?.version)
    }

    fn primary_version(&self) -> u32 {
        self.keys.primary
    }

    fn rewrap(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<Vec<u8>, SealError> {
        let aad = binding.aad();
        let parts = parse(blob)?;
        let dek = self.unwrap_dek(&parts, &aad)?;
        let mut out = self.wrap(self.keys.primary, dek.expose_secret(), &aad)?;
        out.extend_from_slice(parts.body);
        Ok(out)
    }
}

/// A masked hint for the Connections page: `••••` and at most the last 4
/// characters, never more than a quarter of the value (as `mbr-seal`'s
/// `masked_hint`).
pub fn masked_hint(value: &SecretString) -> String {
    let chars: Vec<char> = value.expose_secret().chars().collect();
    let shown = (chars.len() / 4).min(4);
    let tail: String = chars[chars.len() - shown..].iter().collect();
    format!("••••{tail}")
}

#[cfg(test)]
#[path = "secret_sealer_tests.rs"]
mod tests;
