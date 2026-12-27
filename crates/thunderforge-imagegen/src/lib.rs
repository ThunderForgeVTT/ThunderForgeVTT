//! Spec 112: one picture, made on a person's own GPU.
//!
//! [`worker::run`] is the loop that connects a person's machine to their
//! ThunderForge server: hello, claim, fetch the job's reference pictures,
//! generate with progress beats and cancellation, upload or fail.
//! [`protocol`] holds the wire types the server shares.
//!
//! What paints is the shared `mbr-imagegen` crate, re-exported as
//! [`imagegen`]: its port, its adapters and its workflow loader (spec 129).
//! [`statement`] reads what a workflow file says about "leave out" text, which
//! is ours. [`painter::TestPainter`] paints without a GPU, for tests and the
//! e2e stack (feature `painter`).

#[cfg(feature = "painter")]
pub mod painter;
pub mod protocol;
pub mod statement;
pub mod worker;

pub use mbr_imagegen as imagegen;

/// A seed when none was asked for: 32 random bits, as the samplers take.
pub fn random_seed() -> u64 {
    u64::from(uuid::Uuid::new_v4().as_u128() as u32)
}

#[cfg(test)]
mod tests {
    use mbr_imagegen::GenerateError;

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
            GenerateError::Invalid("width"),
        ]
        .map(|e| e.code());
        for code in codes {
            assert!(protocol::FAIL_CODES.contains(&code), "{code}");
        }
    }
}
