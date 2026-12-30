//! Spec 129 (FR-042): whether a generator can paint from reference pictures,
//! as its worker last said. A key stores `supported`, `unsupported`, or NULL
//! for a worker that said nothing, which is given no job with references.

use async_graphql::Enum;
use thunderforge_imagegen::protocol::ReferenceSupport;

/// What a generator does with reference pictures, as GraphQL says it.
#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
#[graphql(name = "ReferenceSupport")]
pub enum ReferenceCapability {
    /// It paints from them.
    Supported,
    /// Its model or setup cannot.
    Unsupported,
    /// It did not say (it predates them): it is treated as one that cannot.
    Unknown,
}

impl ReferenceCapability {
    pub fn of_stored(stored: Option<&str>) -> Self {
        match stored.and_then(ReferenceSupport::parse) {
            Some(ReferenceSupport::Supported) => Self::Supported,
            Some(ReferenceSupport::Unsupported) => Self::Unsupported,
            None => Self::Unknown,
        }
    }
}

/// What several connected generators together offer: one that can is enough,
/// as a job with references goes to it. None connected: `None`.
pub fn combine<'a>(
    stored: impl IntoIterator<Item = Option<&'a str>>,
) -> Option<ReferenceCapability> {
    use ReferenceCapability::{Supported, Unknown, Unsupported};
    stored
        .into_iter()
        .map(ReferenceCapability::of_stored)
        .reduce(|a, b| match (a, b) {
            (Supported, _) | (_, Supported) => Supported,
            (Unknown, _) | (_, Unknown) => Unknown,
            (Unsupported, Unsupported) => Unsupported,
        })
}

/// Said before pictures leave for someone else's machine (FR-025).
pub fn notice(sharer: &str) -> String {
    format!(
        "The reference pictures you choose are sent to {sharer}'s machine with your description."
    )
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn yes_no_and_silence() {
        for (stored, said) in [
            (Some("supported"), ReferenceCapability::Supported),
            (Some("unsupported"), ReferenceCapability::Unsupported),
            (Some("sometimes"), ReferenceCapability::Unknown),
            (None, ReferenceCapability::Unknown),
        ] {
            assert_eq!(ReferenceCapability::of_stored(stored), said);
        }
    }

    #[test]
    fn one_capable_generator_is_enough() {
        assert_eq!(combine([]), None);
        assert_eq!(
            combine([Some("unsupported"), None, Some("supported")]),
            Some(ReferenceCapability::Supported)
        );
        assert_eq!(
            combine([Some("unsupported"), None]),
            Some(ReferenceCapability::Unknown)
        );
        assert_eq!(
            combine([Some("unsupported")]),
            Some(ReferenceCapability::Unsupported)
        );
    }
}
