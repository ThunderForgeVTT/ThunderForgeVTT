//! Spec 125 (research D4, FR-040): the kinds of connection that may be
//! shared. A kind opts in by implementing [`ShareableKind`] and adding
//! itself to [`SHAREABLE`]; a kind that is not listed is refused on every
//! path (`sharing::share` looks the kind up before anything else). Only
//! the image generator (`local_ai`) opts in by this spec.

use async_trait::async_trait;
use sqlx::PgConnection;
use uuid::Uuid;

use super::Targets;
use crate::connection_refusals;

/// What sharing means for one kind of connection.
#[async_trait]
pub trait ShareableKind: Send + Sync {
    /// The kind's name, as `connection_shares.kind` stores it.
    fn kind(&self) -> &'static str;

    /// The kind a refused probe of it is recorded under (spec 124 R5).
    fn refusal_kind(&self) -> connection_refusals::Kind;

    /// Whether `user` owns the connection `connection_id` and it is live.
    async fn owns(
        &self,
        conn: &mut PgConnection,
        user: Uuid,
        connection_id: Uuid,
    ) -> Result<bool, sqlx::Error>;

    /// Whether the connection still exists, unrevoked.
    async fn is_live(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<bool, sqlx::Error>;

    /// The owner's own label for the connection, for their lists.
    async fn connection_name(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<Option<String>, sqlx::Error>;

    /// Whether it can take work now, and what it says it is (a model label).
    async fn online(
        &self,
        conn: &mut PgConnection,
        connection_id: Uuid,
    ) -> Result<(bool, Option<String>), sqlx::Error>;

    /// What it last said it does with reference pictures (spec 129); NULL for
    /// a kind that has no such thing.
    async fn references(
        &self,
        _conn: &mut PgConnection,
        _connection_id: Uuid,
    ) -> Result<Option<String>, sqlx::Error> {
        Ok(None)
    }

    /// Whether a share of it may wait for the sharer's approval.
    fn approval_possible(&self) -> bool {
        true
    }

    /// The target scopes a share of it may choose from.
    fn target_scopes(&self) -> &'static [Targets] {
        &[Targets::OwnCharacters, Targets::WhatTheyMayChange]
    }

    /// Ends the kind's own queued subjects of a share that just ended,
    /// beyond what `end_connection_share` already ended. The ended
    /// subjects' ids.
    async fn end_queued(
        &self,
        _conn: &mut PgConnection,
        _share_id: Uuid,
    ) -> Result<Vec<Uuid>, sqlx::Error> {
        Ok(Vec::new())
    }

    /// The sharer decided a request (or it lapsed): the kind moves its own
    /// subject. Called inside the transaction that records the decision.
    /// The subjects that changed, for their followers.
    async fn on_decided(
        &self,
        _conn: &mut PgConnection,
        _subject_id: Uuid,
        _decision: &Decision,
        _sharer_name: &str,
    ) -> Result<Vec<Uuid>, sqlx::Error> {
        Ok(Vec::new())
    }
}

/// The sharer's decision on a request, as its kind is told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Approved: it joins the queue now.
    Approved,
    /// Declined, with the sharer's reason if they gave one.
    Declined(Option<String>),
    /// No decision within a day.
    Lapsed,
}

/// Every kind that may be shared.
#[cfg(not(test))]
pub static SHAREABLE: &[&dyn ShareableKind] = &[&crate::image_generation::shared::LocalAi];

/// Every kind that may be shared, and the test-only kind (US6).
#[cfg(test)]
pub static SHAREABLE: &[&dyn ShareableKind] =
    &[&crate::image_generation::shared::LocalAi, &TestEcho];

/// The shareable kind by name, or `None` when it does not opt in.
pub fn kind(name: &str) -> Option<&'static dyn ShareableKind> {
    SHAREABLE.iter().copied().find(|k| k.kind() == name)
}

/// Spec 125 US6 (research D4): a kind registered in tests only, to prove
/// sharing is the facility's. Its connection is its owner's own id, always
/// live and online; its subjects are `shared_requests` rows alone, so it
/// declares nothing beyond the trait's defaults.
#[cfg(test)]
pub const TEST_ECHO: &str = "test_echo";

#[cfg(test)]
pub struct TestEcho;

#[cfg(test)]
#[async_trait]
impl ShareableKind for TestEcho {
    fn kind(&self) -> &'static str {
        TEST_ECHO
    }

    fn refusal_kind(&self) -> connection_refusals::Kind {
        connection_refusals::Kind::LocalAi
    }

    async fn owns(
        &self,
        _conn: &mut PgConnection,
        user: Uuid,
        connection_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        Ok(user == connection_id)
    }

    async fn is_live(
        &self,
        _conn: &mut PgConnection,
        _connection_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        Ok(true)
    }

    async fn connection_name(
        &self,
        _conn: &mut PgConnection,
        _connection_id: Uuid,
    ) -> Result<Option<String>, sqlx::Error> {
        Ok(Some("echo".to_owned()))
    }

    async fn online(
        &self,
        _conn: &mut PgConnection,
        _connection_id: Uuid,
    ) -> Result<(bool, Option<String>), sqlx::Error> {
        Ok((true, None))
    }
}
