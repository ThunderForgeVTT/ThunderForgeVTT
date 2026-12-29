//! Spec 026 FR-012 to FR-019: copying a shared collection into a world.
//!
//! One transaction, all-or-nothing. A failure part-way leaves nothing behind
//! (FR-013, SC-006), and that is a property of the shape rather than of
//! remembering to clean up: every step is a `?` inside
//! one `conn.begin()` … `tx.commit()`.
//!
//! # What "independent" means here
//!
//! A copy is independent **to its adopter**. The copied rows carry no source
//! id, and the receipt this returns is not stored: it is handed to the person
//! who copied and then forgotten. That much of spec 026 FR-012 still holds.
//!
//! A copy is traceable **to moderation** (ADR-079, accepted 2026-09-10). Each
//! copied entity is recorded through `moderation::reach::record_adoption`,
//! inside this transaction, so a takedown of the source reaches the copy. That
//! record is read by a takedown's walk and by nothing else — no user, no
//! administrator, no API — and `graphql/adoption_surface_tests.rs` fails if
//! anything but `moderation::reach` touches it.
//!
//! # Ownership
//!
//! `created_by` and `updated_by` are the copier (FR-017a), and no permission
//! grant rows are created — the destination DM has implicit full control, the
//! same convention `copy_shared_ability_to_world_impl` records. FR-017b
//! (re-sharing what you received) then needs no code at all: the copies are
//! ordinary content in the recipient's world.

use async_graphql::{Error, Result as GraphQLResult, SimpleObject};
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth::world_membership::is_dm_of_world;
use crate::collections::MAX_MEMBERS;
use crate::collections::resolve::{MemberResolution, resolve_member};
use crate::graphql::mutations_collection_shares::{UNAVAILABLE, load_active_share, load_members};
use crate::models::CollectionMember;
use crate::state::AppState;

/// Newtype so the transaction closure returns one error type — the same
/// orphan-rule workaround `mutations_item_shares.rs` and
/// `mutations_ability_shares.rs` each declare for themselves.
#[derive(Debug)]
pub struct CopyError(pub String);

impl From<sqlx::Error> for CopyError {
    fn from(e: sqlx::Error) -> Self {
        CopyError(e.to_string())
    }
}

impl From<String> for CopyError {
    fn from(s: String) -> Self {
        CopyError(s)
    }
}

#[derive(SimpleObject, Debug, Clone)]
pub struct CopiedRecord {
    pub member_type: String,
    pub id: Uuid,
    pub name: String,
}

/// What arrived, and what did not.
///
/// Returned to the recipient, never stored — see the module documentation.
#[derive(SimpleObject, Debug, Clone)]
pub struct CopyReceipt {
    pub created: Vec<CopiedRecord>,
    /// FR-015: references that could not be brought across, and members that
    /// were withheld. Declared losses, not silent ones.
    pub fidelity_notes: Vec<String>,
}

/// Testable core of `copySharedCollectionToWorld`.
pub async fn copy_shared_collection_to_world_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    share_code: String,
    destination_world_id: Uuid,
) -> GraphQLResult<CopyReceipt> {
    // FR-009b / FR-016: viewing and copying diverge here. Viewing needed no
    // account; copying needs one, and authority in the destination.
    if !is_dm_of_world(state, user_id, is_admin, destination_world_id).await? {
        return Err(Error::new(
            "You must be the DM (Owner or GM) of the destination world to copy into it",
        ));
    }

    // Resolve membership outside the transaction, because moderation and
    // restriction checks are async. The transaction re-reads the share, so a
    // revocation between here and there still stops the copy.
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let collection_id = load_active_share(&mut conn, &share_code)
        .await
        .map(|s| s.collection_id)
        .map_err(Error::new)?;
    drop(conn);

    let members = load_members(state, collection_id).await?;

    let mut copyable: Vec<CollectionMember> = Vec::new();
    let mut fidelity_notes: Vec<String> = Vec::new();
    let mut withheld = 0usize;
    for member in members {
        match resolve_member(state, &member).await? {
            MemberResolution::Visible { .. } => copyable.push(member),
            // Unnamed, per FR-022. The recipient learns that something was
            // withheld, never what.
            MemberResolution::Withheld | MemberResolution::Gone => withheld += 1,
        }
    }
    if withheld > 0 {
        fidelity_notes.push(format!(
            "{withheld} item{} in this collection {} unavailable and {} not copied.",
            if withheld == 1 { "" } else { "s" },
            if withheld == 1 { "was" } else { "were" },
            if withheld == 1 { "was" } else { "were" },
        ));
    }

    // FR-024: nothing available is a refusal, not an empty success.
    if copyable.is_empty() {
        return Err(Error::new(
            "Nothing in this collection is available to copy",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    pg::copy_in_transaction(
        &mut conn,
        &share_code,
        collection_id,
        &copyable,
        CopyContext {
            destination_world_id,
            user_id,
            rescue: false,
            ability_map: HashMap::new(),
            item_map: HashMap::new(),
            actor_map: HashMap::new(),
            lore_map: HashMap::new(),
            scene_map: HashMap::new(),
            created: Vec::new(),
            notes: fidelity_notes,
        },
    )
    .await
    .map_err(|e| Error::new(e.0))
}

#[path = "copy_pg.rs"]
mod pg;
pub(crate) use pg::rescue_actors;

/// Carried through the copy so each step can re-point references at the copies
/// made by the steps before it.
pub struct CopyContext {
    pub destination_world_id: Uuid,
    pub user_id: Uuid,
    /// Characters going to their player's own world, not a shared copy.
    pub rescue: bool,
    pub ability_map: HashMap<Uuid, Uuid>,
    pub item_map: HashMap<Uuid, Uuid>,
    pub actor_map: HashMap<Uuid, Uuid>,
    pub lore_map: HashMap<Uuid, Uuid>,
    pub scene_map: HashMap<Uuid, Uuid>,
    pub created: Vec<CopiedRecord>,
    pub notes: Vec<String>,
}

impl CopyContext {
    fn references(&self) -> crate::picture_references::copy::Copying {
        crate::picture_references::copy::Copying {
            by: self.user_id,
            destination_world_id: self.destination_world_id,
            rescue: self.rescue,
        }
    }

    pub fn record(&mut self, member_type: &str, id: Uuid, name: &str) {
        self.created.push(CopiedRecord {
            member_type: member_type.to_string(),
            id,
            name: name.to_string(),
        });
    }

    /// FR-015: a reference to something outside the collection is a **declared
    /// loss**, never a silent drop.
    pub fn note_missing_reference(&mut self, owner: &str, referenced: &str) {
        self.notes.push(format!(
            "\"{owner}\" referred to \"{referenced}\", which was not in this collection and was not copied."
        ));
    }
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
