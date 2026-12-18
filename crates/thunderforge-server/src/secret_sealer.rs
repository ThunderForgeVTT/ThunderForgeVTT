//! Sealing the credentials people bring for other services (ADR-125 section 2).
//!
//! A small port, [`SecretSealer`], and its adapter over the shared `mbr-seal`
//! crate ([`MbrSealer`]): envelope encryption with XChaCha20-Poly1305, a data
//! key per value wrapped by the master key, and the value bound to its row
//! with `RecordBinding { table, id: <kind>, tenant: Some(<user id>),
//! schema_version: 1 }`, so a blob moved to another user's row, or another
//! kind, fails as [`SealError::Tampered`]. `crypto.rs` (`v1`) is untouched.
//!
//! The master key is its own secret, read as `mbr-seal` reads it:
//! `MASTER_KEY` (64 hex characters), `MASTER_KEY_FILE` or
//! `MASTER_KEY_BASE64`, with `MASTER_KEY_VERSION` and `MASTER_KEY_V<n>` for
//! rotation (`docs/guides/user-secrets.md` in mbround18-shared).

use std::fmt;
use std::sync::Arc;

use mbr_seal::{KeyRing, MasterKey, RecordBinding, Sealer};
pub use mbr_seal::{SecretString, masked_hint};
use uuid::Uuid;

/// The variables a master key may come from.
pub const MASTER_KEY_VARS: &[&str] = &["MASTER_KEY", "MASTER_KEY_FILE", "MASTER_KEY_BASE64"];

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
}

/// Why a value could not be sealed or opened. Never carries the value or a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealError {
    /// Not a blob this sealer wrote.
    Malformed,
    /// Sealed under a master key version this server does not hold.
    UnknownKeyVersion(u16),
    /// The bytes or the binding do not match what was sealed.
    Tampered,
    /// Sealing itself failed.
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

impl From<mbr_seal::SealError> for SealError {
    fn from(e: mbr_seal::SealError) -> Self {
        match e {
            mbr_seal::SealError::Tampered => SealError::Tampered,
            mbr_seal::SealError::UnknownKeyVersion(v) => SealError::UnknownKeyVersion(v),
            mbr_seal::SealError::Malformed(_) => SealError::Malformed,
            _ => SealError::Failed,
        }
    }
}

/// Seals and opens credentials. One per process, built at start-up.
pub trait SecretSealer: Send + Sync + fmt::Debug {
    fn seal(&self, binding: &Binding<'_>, value: &SecretString) -> Result<Vec<u8>, SealError>;
    fn open(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<SecretString, SealError>;
    /// The master key version a blob was sealed under.
    fn key_version(&self, blob: &[u8]) -> Result<u16, SealError>;
    /// The version new values are sealed under.
    fn primary_version(&self) -> u16;
    /// Re-wrap a blob's data key under the primary version (FR-115). The
    /// value is never re-encrypted.
    fn rewrap(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<Vec<u8>, SealError>;
}

/// The adapter over `mbr-seal`.
pub struct MbrSealer {
    sealer: Sealer,
}

impl fmt::Debug for MbrSealer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MbrSealer")
            .field("primary_version", &self.sealer.ring().primary_version())
            .finish_non_exhaustive()
    }
}

impl MbrSealer {
    pub fn new(ring: KeyRing) -> Self {
        Self {
            sealer: Sealer::builder(ring).build(),
        }
    }

    /// One key, for tests and tools.
    pub fn with_key(version: u16, key: [u8; 32]) -> Self {
        Self::new(KeyRing::new(version, MasterKey::from_bytes(key)))
    }

    /// The sealer the environment configures, `Ok(None)` when no master key
    /// is set: sessions cannot be stored then (research R8).
    pub fn from_env() -> Result<Option<Arc<dyn SecretSealer>>, String> {
        let set = MASTER_KEY_VARS
            .iter()
            .any(|v| std::env::var(v).is_ok_and(|s| !s.trim().is_empty()));
        if !set {
            return Ok(None);
        }
        let ring = KeyRing::from_env().map_err(|e| format!("the master key is unusable: {e}"))?;
        Ok(Some(Arc::new(Self::new(ring))))
    }
}

fn record<'a>(binding: &Binding<'a>, tenant: &'a str) -> RecordBinding<'a> {
    RecordBinding {
        table: binding.table,
        id: binding.kind,
        tenant: Some(tenant),
        schema_version: 1,
    }
}

impl SecretSealer for MbrSealer {
    fn seal(&self, binding: &Binding<'_>, value: &SecretString) -> Result<Vec<u8>, SealError> {
        let tenant = binding.user_id.to_string();
        Ok(self.sealer.seal_secret(&record(binding, &tenant), value)?)
    }

    fn open(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<SecretString, SealError> {
        let tenant = binding.user_id.to_string();
        Ok(self.sealer.open_secret(&record(binding, &tenant), blob)?)
    }

    fn key_version(&self, blob: &[u8]) -> Result<u16, SealError> {
        Ok(Sealer::key_version(blob)?)
    }

    fn primary_version(&self) -> u16 {
        self.sealer.ring().primary_version()
    }

    fn rewrap(&self, binding: &Binding<'_>, blob: &[u8]) -> Result<Vec<u8>, SealError> {
        let tenant = binding.user_id.to_string();
        Ok(self.sealer.rewrap(&record(binding, &tenant), blob)?)
    }
}

#[cfg(test)]
#[path = "secret_sealer_tests.rs"]
mod tests;
