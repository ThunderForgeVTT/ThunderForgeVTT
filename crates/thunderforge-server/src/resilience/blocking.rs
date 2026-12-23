//! Spec 127 US5 (research R6, R11): CPU-heavy work off the async workers.
//!
//! An image decode or an Argon2 hash on an async worker stalls every request
//! that worker would have served. [`run`] moves a job to tokio's blocking
//! pool behind a semaphore (so a burst of uploads cannot occupy every
//! blocking thread or all the memory), and contains its panic. [`run_with_stack`]
//! runs a job on its own thread with an explicit stack, for parsers whose
//! remaining recursion needs more than the blocking pool's 2 MiB.

use std::sync::LazyLock;

use tokio::sync::Semaphore;

use super::panic::{PanicContained, Surface, with_surface};

/// Concurrent image decodes (`THUNDERFORGE_IMAGE_DECODES`, default 2):
/// two decodes at the 256 MiB allocation budget stay under half the pod.
pub static IMAGE_DECODES: LazyLock<Semaphore> =
    LazyLock::new(|| Semaphore::new(env_permits("THUNDERFORGE_IMAGE_DECODES", 2)));

/// Concurrent Argon2 hashes and verifications: one per core.
pub static ARGON2: LazyLock<Semaphore> = LazyLock::new(|| {
    Semaphore::new(
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(2),
    )
});

fn env_permits(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(default)
}

/// Why a blocking job produced nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum BlockingError {
    /// It panicked (logged and counted as `blocking` by the hook).
    Panicked,
    /// The runtime is shutting down.
    Cancelled,
}

impl std::fmt::Display for BlockingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Panicked => f.write_str("the job panicked"),
            Self::Cancelled => f.write_str("the job was cancelled"),
        }
    }
}

impl std::error::Error for BlockingError {}

impl From<PanicContained> for BlockingError {
    fn from(_: PanicContained) -> Self {
        Self::Panicked
    }
}

fn contained<R>(f: impl FnOnce() -> R) -> Result<R, BlockingError> {
    with_surface(Surface::Blocking, || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
    })
    .map_err(|_| BlockingError::Panicked)
}

/// Runs `f` on the blocking pool once `semaphore` grants a permit.
pub async fn run<R, F>(semaphore: &'static Semaphore, f: F) -> Result<R, BlockingError>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let _permit = semaphore
        .acquire()
        .await
        .map_err(|_| BlockingError::Cancelled)?;
    tokio::task::spawn_blocking(move || contained(f))
        .await
        .map_err(|_| BlockingError::Cancelled)?
}

/// An image decode off the async workers, at most
/// `THUNDERFORGE_IMAGE_DECODES` at once: every upload's transcode goes
/// through here, so ten large pictures at once cannot hold every worker.
pub async fn decode<R, F>(bytes: Vec<u8>, f: F) -> Result<R, BlockingError>
where
    F: FnOnce(&[u8]) -> R + Send + 'static,
    R: Send + 'static,
{
    run(&IMAGE_DECODES, move || f(&bytes)).await
}

/// Runs `f` on a thread of its own with a `stack`-byte stack.
pub async fn run_with_stack<R, F>(stack: usize, f: F) -> Result<R, BlockingError>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("tf-deep-parse".into())
        .stack_size(stack)
        .spawn(move || {
            let _ = tx.send(contained(f));
        })
        .map_err(|_| BlockingError::Cancelled)?;
    rx.await.map_err(|_| BlockingError::Cancelled)?
}
