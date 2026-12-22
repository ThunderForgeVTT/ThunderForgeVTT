//! Spec 126: rules that act, on the server. The pure rules are
//! `thunderforge_rules`; this module holds what the server adds around them.

pub(crate) mod attack;
pub(crate) mod checks;
pub mod coverage;
pub mod marks;
pub mod metrics;

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod coverage_tests;

#[cfg(test)]
#[path = "import_tests.rs"]
mod import_tests;
