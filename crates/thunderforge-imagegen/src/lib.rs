//! Spec 112: one picture, made on a person's own GPU.
//!
//! [`ImageGenerator`] is the port: give it a description and a size, get a
//! picture back, or a bounded [`GenerateError`]. Adapters:
//!
//! - [`comfyui::ComfyUi`] drives a ComfyUI on the same machine
//!   (feature `comfyui`, the default);
//! - [`mem::MemGenerator`] answers a fixed picture, for tests and the e2e
//!   stack (feature `mem`).
//!
//! [`worker::run`] is the loop that connects a person's machine to their
//! ThunderForge server: hello, claim, generate with progress beats and
//! cancellation, upload or fail. [`protocol`] holds the wire types the server
//! shares.
//!
//! TODO(shared): mbr-imagegen. The port, the adapters and [`workflow`] are
//! generic and proposed upstream; [`protocol`] and [`worker`] are
//! ThunderForge's and stay here.

use bytes::Bytes;
use tokio_util::sync::CancellationToken;

#[cfg(feature = "comfyui")]
pub mod comfyui;
#[cfg(feature = "mem")]
pub mod mem;
pub mod protocol;
pub mod worker;
pub mod workflow;

pub use tokio_util::sync::CancellationToken as Cancel;

/// What a generator says about itself, for provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratorInfo {
    /// `comfyui` or `mem`.
    pub adapter: &'static str,
    /// What the person calls the model: `FLUX.1 [schnell] fp8`.
    pub model_label: String,
    /// `sha256:<hex>` of the workflow file, when there is one.
    pub workflow_fingerprint: Option<String>,
    /// Spec 116: what the model does with a "leave out" description; `None`
    /// when nobody stated it.
    pub negative_prompt: Option<protocol::NegativePromptSupport>,
}

/// One picture to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateRequest {
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    /// `None`: the generator picks one and reports it.
    pub seed: Option<u64>,
    /// Sent to the backend as its client id (the job's id).
    pub run_label: String,
    /// The most bytes the picture may be; enforced while it streams in.
    pub max_bytes: u64,
}

/// A picture made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedImage {
    pub bytes: Bytes,
    pub content_type: String,
    pub seed_used: Option<u64>,
}

/// Why a picture was not made. Messages never carry an address, a key or
/// the description.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GenerateError {
    #[error("the image generator could not be reached")]
    Unreachable,
    #[error("the image generator is busy")]
    Busy,
    #[error("the image generator refused the workflow: {0}")]
    Refused(String),
    #[error("the image generator ran out of GPU memory")]
    OutOfMemory,
    #[error("the image generator took too long")]
    Timeout,
    #[error("cancelled")]
    Cancelled,
    #[error("the image generator returned something that is not a usable picture: {0}")]
    BadOutput(String),
    #[error("the image generator answered unexpectedly: {0}")]
    Protocol(String),
}

impl GenerateError {
    /// The fail route's code (contracts/worker-protocol.md §1).
    pub fn code(&self) -> &'static str {
        match self {
            GenerateError::Unreachable => "generator_unreachable",
            GenerateError::Refused(_) => "workflow_refused",
            GenerateError::OutOfMemory => "out_of_memory",
            GenerateError::BadOutput(_) => "bad_output",
            GenerateError::Cancelled => "cancelled",
            GenerateError::Timeout => "timeout",
            GenerateError::Busy | GenerateError::Protocol(_) => "other",
        }
    }
}

/// The port.
#[async_trait::async_trait]
pub trait ImageGenerator: Send + Sync {
    fn describe(&self) -> GeneratorInfo;
    async fn health(&self) -> Result<(), GenerateError>;
    /// Makes one picture. Returns [`GenerateError::Cancelled`] promptly after
    /// `cancel`, having stopped only its own run.
    async fn generate(
        &self,
        req: GenerateRequest,
        cancel: CancellationToken,
    ) -> Result<GeneratedImage, GenerateError>;
}

/// A seed when none was asked for: 32 random bits, as ComfyUI's samplers
/// take.
pub fn random_seed() -> u64 {
    u64::from(uuid::Uuid::new_v4().as_u128() as u32)
}

/// `sha256:<hex>` of some bytes.
pub fn sha256_fingerprint(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for byte in digest.iter() {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_a_fail_route_code() {
        let codes = [
            GenerateError::Unreachable,
            GenerateError::Busy,
            GenerateError::Refused("x".into()),
            GenerateError::OutOfMemory,
            GenerateError::Timeout,
            GenerateError::Cancelled,
            GenerateError::BadOutput("x".into()),
            GenerateError::Protocol("x".into()),
        ]
        .map(|e| e.code());
        for code in codes {
            assert!(protocol::FAIL_CODES.contains(&code), "{code}");
        }
    }

    #[test]
    fn fingerprint_is_prefixed_hex() {
        let f = sha256_fingerprint(b"abc");
        assert_eq!(
            f,
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
