//! User Story 3: changes made in the repository, brought back under a decision.
//!
//! # This is the module that removes the guarantee
//!
//! Everything else in `lore_sync` is unable to damage a world *by
//! construction*: it reads every lore table and writes none, so "a
//! synchronisation cannot alter lore" is a property of the code's shape rather
//! than of anyone's care. This module writes lore. The module docs upstairs
//! say that a change adding a write path has left the first delivery — this is
//! that change, arriving deliberately and with the guarantee it removes
//! replaced piece by piece rather than dropped.
//!
//! What replaces it:
//!
//! * **FR-022 is a type.** [`IncomingEnabled`] cannot be constructed from a
//!   connection that has not enabled incoming acceptance, and every function
//!   here that detects, records, or applies anything demands one. A world that
//!   never enabled it is not protected by a forgotten `if`; there is no
//!   spelling of the call that reaches it.
//! * **FR-023 is a column.** A detected change is a row in
//!   `lore_pending_incoming_changes` with `status = 'pending'`, and nothing
//!   reads a pending row as an instruction. [`accept_pg`] is the only function in
//!   this module that writes to a lore table, and it takes a user id because
//!   there is no acceptance without an accepter.
//! * **FR-024 is an absence.** [`DetectedChange::Update`] carries the incoming
//!   text and the identity of the app-side revision — never a combination of
//!   the two. There is no merge function here, no "prefer theirs" flag, and no
//!   column in the table to put a merged body in. The reviewer chooses a whole
//!   text; the system never composes one.
//! * **FR-026 is a `kind`.** A file that disappeared becomes a
//!   [`DetectedChange::Deletion`] proposal, and accepting one returns
//!   [`Acceptance::DeletionConfirmed`] rather than deleting anything — see that
//!   variant for why the deletion itself is not performed here. Declining is
//!   reversed by the very next export pass, because the exported-entry record
//!   still names a file that is no longer on disk and `apply` writes it back.
//! * **FR-027 is a `HashMap` lookup and nothing else.** The only thing that
//!   associates a file with an entry is the durable identifier in its header.
//!   No function in this module reads a path or a title in order to decide
//!   what a file is about; paths appear only in what a human is shown.
//!
//! # Why detection is pure
//!
//! [`detect`] takes the repository's files and what the world believes it
//! exported, and returns proposals. No network, no clone, no database, no
//! clock. That is what lets "a world without incoming enabled is never
//! modified" and "a file with a stranger's front matter is never matched to an
//! existing entry" be tested as claims about a `Vec` rather than as claims
//! about an integration that somebody has to stand up first — the same
//! argument `plan.rs` makes for the outbound direction, and worth more here,
//! because here being wrong costs a world its words.
//!
//! # No inbound endpoint, ever
//!
//! FR-034a. Detection runs on the polling pass, from remote state that pass
//! already fetched. Nothing in this module is reachable from an HTTP route a
//! repository host could call, and nothing here should ever become so: an
//! endpoint that a third party can make fire is a write path into a world's
//! lore whose trigger the platform does not control.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use uuid::Uuid;

use crate::lore_sync::{document, paths};
use crate::models::{LorePendingIncomingChange, LoreRepositoryConnection};

/// Proof that a connection has enabled acceptance of incoming changes.
///
/// FR-022 in the type system. Export must be usable without import, and a
/// world that never turned acceptance on must never be modified by anything in
/// its repository — so rather than every function here beginning with the same
/// `if connection.incoming_enabled` that one of them will eventually be
/// written without, the check happens once, in the only place that can make
/// one of these.
///
/// A deactivated connection (FR-041a) cannot produce one either. An
/// enforcement deactivation that a repository could still write through would
/// not be a deactivation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IncomingEnabled {
    connection_id: Uuid,
    world_id: Uuid,
}

impl IncomingEnabled {
    /// `None` unless this connection accepts incoming changes and is not
    /// deactivated. The fields are private and there is no other constructor:
    /// a caller cannot assemble one for a world that has not opted in.
    pub fn for_connection(connection: &LoreRepositoryConnection) -> Option<Self> {
        if !connection.incoming_enabled || connection.state == "deactivated" {
            return None;
        }
        Some(Self {
            connection_id: connection.id,
            world_id: connection.world_id,
        })
    }

    pub fn connection_id(&self) -> Uuid {
        self.connection_id
    }

    pub fn world_id(&self) -> Uuid {
        self.world_id
    }
}

/// A file as the polling pass found it in the working clone.
#[derive(Debug, Clone)]
pub struct RepositoryFile {
    /// Relative to the world's subtree. Shown to a reviewer; never matched on.
    pub path: String,
    /// The file's bytes as text, front matter included.
    pub contents: String,
}

/// What the world believes it exported for one entry, and what that entry says
/// now.
///
/// Assembled by the caller from `lore_exported_entries` joined to the entry and
/// its revisions. Both bodies are in **authored** form — the app's own link
/// syntax — because that is the form an incoming body is compared against and
/// eventually stored in.
#[derive(Debug, Clone)]
pub struct ExportedEntry {
    pub lore_entry_id: Uuid,
    pub title: String,
    /// Where we last wrote this entry's file, relative to the subtree.
    pub current_path: String,
    /// The revision the exported file was built from — the common ancestor.
    pub exported_revision_id: Option<Uuid>,
    /// The markdown that revision held.
    pub exported_body: String,
    /// The entry's current revision in the app.
    pub current_revision_id: Option<Uuid>,
    /// The markdown the entry holds now.
    pub current_body: String,
}

/// One thing the repository proposes.
///
/// A proposal, in every variant. Nothing in this enum has happened to a world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectedChange {
    /// A file matched to an entry by the identifier in its header, whose text
    /// differs from what we exported.
    Update {
        lore_entry_id: Uuid,
        repository_path: String,
        /// The repository's text, in authored form, whole. Never combined with
        /// the app's text (FR-024).
        incoming_body: String,
        base_revision_id: Option<Uuid>,
        app_revision_id: Option<Uuid>,
        /// FR-024: the entry moved on in the app too, so a reviewer is choosing
        /// between two texts rather than confirming one.
        also_changed_in_app: bool,
    },
    /// A file carrying no identifier this world recognises (FR-027).
    ///
    /// It names no entry, because it was matched to none. The title is a
    /// suggestion for the entry that would be created, taken from the file's
    /// own header or its filename — a label on a proposal, not a match.
    NewEntry {
        repository_path: String,
        proposed_title: String,
        incoming_body: String,
    },
    /// An entry whose file is no longer in the repository (FR-026).
    ///
    /// A proposal to delete. Never a deletion.
    Deletion {
        lore_entry_id: Uuid,
        repository_path: String,
    },
}

/// Compare a repository against a world, and say what the repository proposes.
///
/// Pure: no clock, no network, no database. Given the same inputs it returns
/// the same proposals, which is what makes the rules below testable as
/// arithmetic rather than as integration.
///
/// `excluded_from_export` is the set of entries the export plan is currently
/// withholding — moderation-disabled ones (FR-015). A file bearing one of
/// those identifiers produces **nothing at all**: not an update, because the
/// entry is disabled; not a proposed new entry, because that would let text a
/// takedown removed re-enter the world under a fresh id; and not a deletion,
/// because its file's absence is our own doing rather than the user's.
///
/// `_gate` is unread on purpose. It is not a parameter this function consults,
/// it is a parameter this function *requires*, so that FR-022 is enforced by
/// the signature and cannot be forgotten at a call site.
/// The entries a takedown is currently withholding from export.
///
/// # Why this is a type rather than a slice
///
/// Because the slice version had a hole with a very bad shape. `detect` needs
/// to know which entries moderation is withholding, or a disabled entry's file
/// — still sitting in the repository, because the platform cannot delete what
/// it does not control — comes back as a *proposed new entry* and a Game
/// Master can accept the takedown straight back into their world.
///
/// As a `&[Uuid]` that safety depended on every caller remembering to fill it,
/// and `&[]` compiled. This is the one property in this module that a caller
/// could silently get wrong, and the consequence is undoing a legal obligation
/// — so it is worth a type.
///
/// The only constructor asks moderation. There is no `empty()`, and a caller
/// that has no database connection cannot produce one at all.
pub struct WithheldByModeration(HashSet<Uuid>);

impl WithheldByModeration {
    /// Ask moderation which of a world's entries are disabled right now.
    ///
    /// Deliberately re-asked per detection rather than cached: a takedown that
    /// lands between two passes must take effect on the next one, and a cached
    /// answer would let a disabled entry be proposed for however long the cache
    /// lived.
    pub async fn for_world(state: &crate::AppState, world_id: Uuid) -> Result<Self, IncomingError> {
        let ids: Vec<Uuid> = sqlx::query_scalar!(
            "SELECT id FROM world_lore_entries WHERE world_id = $1",
            world_id
        )
        .fetch_all(&state.pg)
        .await
        .map_err(IncomingError::Database)?;

        // See `plan.rs`: the moderation tables key on `world_lore_entry`, and
        // this passed the link-target vocabulary's `lore_entry` instead.
        let visible = crate::moderation::filter_visible(
            state,
            crate::graphql::types::ModerationEntityType::WorldLoreEntry.as_db_str(),
            ids.clone(),
            |id| *id,
        )
        .await
        .map_err(|_| {
            IncomingError::Database(sqlx::Error::Protocol("moderation filter failed".into()))
        })?;

        let visible: HashSet<Uuid> = visible.into_iter().collect();
        Ok(Self(
            ids.into_iter().filter(|id| !visible.contains(id)).collect(),
        ))
    }

    /// For tests that are about detection rather than about moderation.
    ///
    /// `#[cfg(test)]` on purpose: in a build that ships, the only way to get
    /// one of these is to ask moderation.
    #[cfg(test)]
    pub fn exactly(ids: &[Uuid]) -> Self {
        Self(ids.iter().copied().collect())
    }

    fn contains(&self, id: &Uuid) -> bool {
        self.0.contains(id)
    }
}

pub fn detect(
    _gate: &IncomingEnabled,
    files: &[RepositoryFile],
    exported: &[ExportedEntry],
    excluded_from_export: &WithheldByModeration,
) -> Vec<DetectedChange> {
    let excluded = excluded_from_export;

    // The ONLY association between a file and an entry (FR-027). There is
    // deliberately no map keyed by path and none keyed by title; a reader
    // checking that FR-027 holds should be able to check it by looking for
    // such a map and not finding one.
    let by_id: HashMap<Uuid, &ExportedEntry> = exported
        .iter()
        .map(|entry| (entry.lore_entry_id, entry))
        .collect();

    let mut accounted_for: HashSet<Uuid> = HashSet::new();
    let mut changes = Vec::new();

    for file in files {
        let parsed = match document::parse(&file.contents) {
            Ok(parsed) => parsed,
            Err(_) => {
                // No readable front matter is FR-027's central case: a Game
                // Master wrote a new file in their editor. It is offered as a
                // new entry, and no attempt whatever is made to guess which
                // existing entry it "really" is.
                //
                // The body is the whole file, front matter attempt and all: a
                // header we could not parse is prose the author wrote, and
                // eating it would lose their words to a parser's opinion.
                changes.push(DetectedChange::NewEntry {
                    repository_path: file.path.clone(),
                    proposed_title: title_from_filename(&file.path),
                    incoming_body: file.contents.clone(),
                });
                continue;
            }
        };

        if excluded.contains(&parsed.header.id) {
            continue;
        }

        let Some(entry) = by_id.get(&parsed.header.id) else {
            // An identifier we do not recognise is no identifier at all. It may
            // be another world's file, or an id a user invented; either way it
            // matches nothing here, and a file that matches nothing is a
            // proposal for a new entry.
            let title = parsed.header.title.trim();
            changes.push(DetectedChange::NewEntry {
                repository_path: file.path.clone(),
                proposed_title: if title.is_empty() {
                    title_from_filename(&file.path)
                } else {
                    title.to_string()
                },
                incoming_body: restore_authored_links(&parsed.body, &file.path, exported),
            });
            continue;
        };

        accounted_for.insert(entry.lore_entry_id);

        let incoming = restore_authored_links(&parsed.body, &file.path, exported);

        // Two ways for a file to propose nothing: it still holds what we wrote,
        // or it already holds what the app now says. The second matters because
        // a pass that exported an edit and then re-read it must not offer the
        // Game Master their own edit back.
        if incoming == entry.exported_body || incoming == entry.current_body {
            continue;
        }

        changes.push(DetectedChange::Update {
            lore_entry_id: entry.lore_entry_id,
            repository_path: file.path.clone(),
            incoming_body: incoming,
            base_revision_id: entry.exported_revision_id,
            app_revision_id: entry.current_revision_id,
            // FR-024. Answered from recorded revisions, not from timestamps:
            // the entry has moved on in the app exactly when its current
            // revision is not the one the file was built from.
            also_changed_in_app: entry.current_revision_id != entry.exported_revision_id,
        });
    }

    for entry in exported {
        if accounted_for.contains(&entry.lore_entry_id) || excluded.contains(&entry.lore_entry_id) {
            continue;
        }
        changes.push(DetectedChange::Deletion {
            lore_entry_id: entry.lore_entry_id,
            repository_path: entry.current_path.clone(),
        });
    }

    changes
}

/// A readable name for a file that carries none.
///
/// This is **not** matching by filename: nothing is looked up with it. It is
/// the placeholder title of an entry that does not exist yet, so a reviewer
/// sees "The Salt Road" rather than a path, and it is theirs to change.
fn title_from_filename(path: &str) -> String {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let stem = leaf.strip_suffix(".md").unwrap_or(leaf);
    if stem.trim().is_empty() {
        "Untitled".to_string()
    } else {
        stem.to_string()
    }
}

/// Repository link form back to authored form.
///
/// The inverse of what export did, computed the same way export computed it —
/// from each exported entry's recorded path — so that a round trip with no
/// edit produces byte-identical markdown (SC-008) and therefore proposes
/// nothing. A destination that is not one of this world's exported files is
/// left exactly as the author wrote it.
fn restore_authored_links(body: &str, self_path: &str, exported: &[ExportedEntry]) -> String {
    let mut by_destination: HashMap<String, String> = HashMap::new();
    for entry in exported {
        if entry.current_path == self_path {
            continue;
        }
        by_destination.insert(
            paths::relative_link(self_path, &entry.current_path),
            entry.title.clone(),
        );
    }

    document::restore_links(body, |destination| by_destination.get(destination).cloned())
}

/// Why an acceptance or a refusal could not be carried out.
#[derive(Debug)]
pub enum IncomingError {
    /// No such undecided change for this connection. Covers a change already
    /// decided, one belonging to another connection, and one that never
    /// existed — deliberately one variant, because distinguishing them for a
    /// caller who supplied an id they should not have would be answering a
    /// question about another world's data.
    NotPending,
    /// The row is internally inconsistent — a kind whose required field is
    /// absent. The database's CHECK constraints make this unreachable through
    /// this module; it exists so that a row written by something else fails
    /// loudly rather than being interpreted generously.
    Malformed(&'static str),
    Database(sqlx::Error),
}

impl std::fmt::Display for IncomingError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPending => write!(formatter, "no such pending incoming change"),
            Self::Malformed(what) => write!(formatter, "incoming change is malformed: {what}"),
            Self::Database(error) => write!(formatter, "database error: {error}"),
        }
    }
}

impl std::error::Error for IncomingError {}

impl From<sqlx::Error> for IncomingError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Persist detected proposals for review, replacing any earlier undecided
/// proposal for the same entry.
///
/// Replacing rather than appending is what the partial unique indexes in the
/// migration require, and the reason is a user-facing one: two pending rows for
/// one entry is two accept buttons for one entry, and pressing both writes the
/// older text last.
///
/// A decided row is never touched. The history of what the repository has
/// proposed for an entry, and what was done about it, is the audit trail
/// FR-023 is worth having.
pub async fn record_pg(
    conn: &mut sqlx::PgConnection,
    gate: &IncomingEnabled,
    changes: &[DetectedChange],
) -> Result<Vec<Uuid>, IncomingError> {
    let now = Utc::now().naive_utc();
    let mut ids = Vec::with_capacity(changes.len());

    for change in changes {
        let row = row_for(gate, change, now);

        // Matched by entry, or — for a proposal that names no entry — by the
        // file it came from, which is the only identity a thing that does not
        // exist yet has.
        let existing: Option<Uuid> = match row.lore_entry_id {
            Some(entry_id) => {
                sqlx::query_scalar!(
                    "SELECT id FROM lore_pending_incoming_changes
                     WHERE connection_id = $1 AND status = $2 AND lore_entry_id = $3
                     LIMIT 1",
                    gate.connection_id,
                    STATUS_PENDING,
                    entry_id,
                )
                .fetch_optional(&mut *conn)
                .await?
            }
            None => {
                sqlx::query_scalar!(
                    "SELECT id FROM lore_pending_incoming_changes
                     WHERE connection_id = $1 AND status = $2 AND lore_entry_id IS NULL
                       AND repository_path = $3
                     LIMIT 1",
                    gate.connection_id,
                    STATUS_PENDING,
                    row.repository_path,
                )
                .fetch_optional(&mut *conn)
                .await?
            }
        };

        match existing {
            Some(id) => {
                sqlx::query!(
                    "UPDATE lore_pending_incoming_changes
                     SET kind = $2, repository_path = $3, proposed_title = $4,
                         incoming_body = $5, base_revision_id = $6, app_revision_id = $7,
                         also_changed_in_app = $8, detected_at = $9
                     WHERE id = $1",
                    id,
                    row.kind,
                    row.repository_path,
                    row.proposed_title,
                    row.incoming_body,
                    row.base_revision_id,
                    row.app_revision_id,
                    row.also_changed_in_app,
                    now,
                )
                .execute(&mut *conn)
                .await?;
                ids.push(id);
            }
            None => {
                insert_row(conn, &row).await?;
                ids.push(row.id);
            }
        }
    }

    Ok(ids)
}

/// One proposal row as it stands.
async fn insert_row(
    conn: &mut sqlx::PgConnection,
    row: &LorePendingIncomingChange,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO lore_pending_incoming_changes (
             id, connection_id, lore_entry_id, kind, repository_path,
             proposed_title, incoming_body, base_revision_id, app_revision_id,
             also_changed_in_app, status, detected_at, decided_at, decided_by,
             applied_revision_id, created_entry_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        row.id,
        row.connection_id,
        row.lore_entry_id,
        row.kind,
        row.repository_path,
        row.proposed_title,
        row.incoming_body,
        row.base_revision_id,
        row.app_revision_id,
        row.also_changed_in_app,
        row.status,
        row.detected_at,
        row.decided_at,
        row.decided_by,
        row.applied_revision_id,
        row.created_entry_id,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

const STATUS_PENDING: &str = "pending";
const STATUS_ACCEPTED: &str = "accepted";
const STATUS_DECLINED: &str = "declined";

const KIND_UPDATE: &str = "update";
const KIND_NEW_ENTRY: &str = "new_entry";
const KIND_DELETION: &str = "deletion";

fn row_for(
    gate: &IncomingEnabled,
    change: &DetectedChange,
    now: chrono::NaiveDateTime,
) -> LorePendingIncomingChange {
    let base = LorePendingIncomingChange {
        id: Uuid::now_v7(),
        connection_id: gate.connection_id,
        lore_entry_id: None,
        kind: KIND_UPDATE.to_string(),
        repository_path: String::new(),
        proposed_title: None,
        incoming_body: None,
        base_revision_id: None,
        app_revision_id: None,
        also_changed_in_app: false,
        status: STATUS_PENDING.to_string(),
        detected_at: now,
        decided_at: None,
        decided_by: None,
        applied_revision_id: None,
        created_entry_id: None,
    };

    match change {
        DetectedChange::Update {
            lore_entry_id,
            repository_path,
            incoming_body,
            base_revision_id,
            app_revision_id,
            also_changed_in_app,
        } => LorePendingIncomingChange {
            lore_entry_id: Some(*lore_entry_id),
            kind: KIND_UPDATE.to_string(),
            repository_path: repository_path.clone(),
            incoming_body: Some(incoming_body.clone()),
            base_revision_id: *base_revision_id,
            app_revision_id: *app_revision_id,
            also_changed_in_app: *also_changed_in_app,
            ..base
        },
        DetectedChange::NewEntry {
            repository_path,
            proposed_title,
            incoming_body,
        } => LorePendingIncomingChange {
            lore_entry_id: None,
            kind: KIND_NEW_ENTRY.to_string(),
            repository_path: repository_path.clone(),
            proposed_title: Some(proposed_title.clone()),
            incoming_body: Some(incoming_body.clone()),
            ..base
        },
        DetectedChange::Deletion {
            lore_entry_id,
            repository_path,
        } => LorePendingIncomingChange {
            lore_entry_id: Some(*lore_entry_id),
            kind: KIND_DELETION.to_string(),
            repository_path: repository_path.clone(),
            incoming_body: None,
            ..base
        },
    }
}

/// Everything awaiting a decision for one connection, newest first.
///
/// The review surface's read. It returns rows and nothing else — reading this
/// list has no effect on a world, which is the property that lets it be called
/// from anywhere without thinking about it.
pub async fn pending_pg(
    conn: &mut sqlx::PgConnection,
    gate: &IncomingEnabled,
) -> Result<Vec<LorePendingIncomingChange>, IncomingError> {
    Ok(sqlx::query_as!(
        LorePendingIncomingChange,
        "SELECT id, connection_id, lore_entry_id, kind, repository_path, proposed_title,
                incoming_body, base_revision_id, app_revision_id, also_changed_in_app, status,
                detected_at, decided_at, decided_by, applied_revision_id, created_entry_id
         FROM lore_pending_incoming_changes
         WHERE connection_id = $1 AND status = $2
         ORDER BY detected_at DESC",
        gate.connection_id,
        STATUS_PENDING,
    )
    .fetch_all(&mut *conn)
    .await?)
}

/// What accepting a change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acceptance {
    /// An existing entry gained an ordinary revision carrying the incoming
    /// text (FR-025).
    Updated {
        lore_entry_id: Uuid,
        revision_id: Uuid,
    },
    /// A proposed new entry became an entry (FR-027).
    Created {
        lore_entry_id: Uuid,
        revision_id: Uuid,
    },
    /// A deletion was confirmed, and **nothing has been deleted yet**.
    ///
    /// FR-026 is satisfied at the point the confirmation is recorded; the
    /// deletion itself is left to the world's own lore-deletion path, which
    /// re-parents the entry's children to their grandparent rather than
    /// orphaning them (031/T072) and cleans up permissions, links and images.
    /// Reimplementing that here would be a second definition of what deleting
    /// a lore entry means, and the two would drift — with the copy that drifts
    /// being the one nobody uses day to day.
    ///
    /// The caller is therefore obliged to perform the deletion. It is a
    /// deliberate obligation rather than an oversight: a mutation that
    /// confirms and does not delete leaves an entry the user asked to remove,
    /// which is visible and recoverable, where the alternative — this module
    /// growing its own deletion — is a second way to destroy lore.
    DeletionConfirmed { lore_entry_id: Uuid },
}

/// Apply an accepted change as an ordinary revision, attributed to the
/// accepting user (FR-025).
///
/// "Ordinary" is the requirement and it is meant literally: the row goes into
/// `world_lore_revisions` alongside every revision a person typed, so the
/// entry's history stays complete, restoring to it works, and nothing that
/// reads lore history has to learn about repositories. What marks it as having
/// come from the repository is `applied_revision_id` on the accepted proposal
/// pointing back at it — see the migration for why that mark lives there and
/// not as a column on the revisions table.
///
/// The whole of it is one transaction. A revision written without the proposal
/// being marked accepted would be a world change with no record of who agreed
/// to it, and the proposal would still be offered — twice-accepting the same
/// text.
pub async fn accept_pg(
    conn: &mut sqlx::PgConnection,
    gate: &IncomingEnabled,
    change_id: Uuid,
    accepting_user: Uuid,
) -> Result<Acceptance, IncomingError> {
    use sqlx::Connection;
    let mut tx = conn.begin().await?;
    // Scoped to the gate's connection, so an id from another world's
    // review surface finds nothing. Locked for the duration, so two
    // reviewers pressing accept at the same moment produce one revision
    // rather than two.
    let change = sqlx::query_as!(
        LorePendingIncomingChange,
        "SELECT id, connection_id, lore_entry_id, kind, repository_path, proposed_title,
                incoming_body, base_revision_id, app_revision_id, also_changed_in_app, status,
                detected_at, decided_at, decided_by, applied_revision_id, created_entry_id
         FROM lore_pending_incoming_changes
         WHERE id = $1 AND connection_id = $2 AND status = $3
         LIMIT 1
         FOR UPDATE",
        change_id,
        gate.connection_id,
        STATUS_PENDING,
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(IncomingError::NotPending)?;

    let now = Utc::now().naive_utc();

    let acceptance = match change.kind.as_str() {
        KIND_DELETION => {
            let lore_entry_id = change
                .lore_entry_id
                .ok_or(IncomingError::Malformed("a deletion names no entry"))?;
            decide(&mut tx, change.id, STATUS_ACCEPTED, accepting_user, now).await?;
            Acceptance::DeletionConfirmed { lore_entry_id }
        }
        KIND_UPDATE => {
            let lore_entry_id = change
                .lore_entry_id
                .ok_or(IncomingError::Malformed("an update names no entry"))?;
            let body = change
                .incoming_body
                .clone()
                .ok_or(IncomingError::Malformed("an update carries no text"))?;

            let revision_id =
                write_revision(&mut tx, lore_entry_id, &body, accepting_user, now).await?;

            sqlx::query!(
                "UPDATE world_lore_entries
                 SET content = $2, current_revision_id = $3, updated_at = $4
                 WHERE id = $1",
                lore_entry_id,
                body,
                revision_id,
                now,
            )
            .execute(&mut *tx)
            .await?;

            reindex_links(&mut tx, gate.world_id, lore_entry_id, &body).await?;
            decide(&mut tx, change.id, STATUS_ACCEPTED, accepting_user, now).await?;
            sqlx::query!(
                "UPDATE lore_pending_incoming_changes SET applied_revision_id = $2 WHERE id = $1",
                change.id,
                revision_id,
            )
            .execute(&mut *tx)
            .await?;

            Acceptance::Updated {
                lore_entry_id,
                revision_id,
            }
        }
        KIND_NEW_ENTRY => {
            let body = change
                .incoming_body
                .clone()
                .ok_or(IncomingError::Malformed("a new entry carries no text"))?;
            let title = change
                .proposed_title
                .clone()
                .unwrap_or_else(|| "Untitled".to_string());

            // A brand-new id. The identifier the file carried, if it
            // carried one, is not reused: it named nothing here, and
            // adopting a stranger's id would let a file choose what an
            // entry in this world is called from the outside.
            let lore_entry_id = Uuid::now_v7();
            let slug = crate::markdown::slug::unique_slug_for_world_pg(
                &mut tx,
                gate.world_id,
                &title,
                None,
            )
            .await?;

            // The accepting user is the creator, not the repository and not
            // the connection's owner. Somebody in this world took
            // responsibility for this text existing here.
            sqlx::query!(
                "INSERT INTO world_lore_entries
                     (id, world_id, title, slug, content, created_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                lore_entry_id,
                gate.world_id,
                title,
                slug,
                body,
                accepting_user,
                now,
                now,
            )
            .execute(&mut *tx)
            .await?;

            let revision_id =
                write_revision(&mut tx, lore_entry_id, &body, accepting_user, now).await?;
            sqlx::query!(
                "UPDATE world_lore_entries SET current_revision_id = $2 WHERE id = $1",
                lore_entry_id,
                revision_id,
            )
            .execute(&mut *tx)
            .await?;

            reindex_links(&mut tx, gate.world_id, lore_entry_id, &body).await?;
            decide(&mut tx, change.id, STATUS_ACCEPTED, accepting_user, now).await?;
            sqlx::query!(
                "UPDATE lore_pending_incoming_changes
                 SET applied_revision_id = $2, created_entry_id = $3
                 WHERE id = $1",
                change.id,
                revision_id,
                lore_entry_id,
            )
            .execute(&mut *tx)
            .await?;

            Acceptance::Created {
                lore_entry_id,
                revision_id,
            }
        }
        _ => return Err(IncomingError::Malformed("unknown kind")),
    };
    tx.commit().await?;
    Ok(acceptance)
}

/// Refuse a proposed change.
///
/// Writes nothing to any lore table — that is the whole of what declining
/// means, and it is why this function is three lines. FR-026's "a declined
/// deletion MUST be reversed on the next synchronisation" needs no code here
/// either: the entry is still in the world, so the next export plan still
/// contains its file, the exported-entry record still names the path, and
/// `apply` writes a file that is missing. The reversal is the ordinary export
/// pass doing its ordinary job, which is a far better guarantee than a special
/// case that has to remember.
pub async fn decline_pg(
    conn: &mut sqlx::PgConnection,
    gate: &IncomingEnabled,
    change_id: Uuid,
    declining_user: Uuid,
) -> Result<(), IncomingError> {
    let now = Utc::now().naive_utc();
    let affected = sqlx::query!(
        "UPDATE lore_pending_incoming_changes
         SET status = $4, decided_at = $5, decided_by = $6
         WHERE id = $1 AND connection_id = $2 AND status = $3",
        change_id,
        gate.connection_id,
        STATUS_PENDING,
        STATUS_DECLINED,
        now,
        declining_user,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(IncomingError::NotPending);
    }
    Ok(())
}

/// Whether a revision came from a repository (FR-025's mark, read back).
///
/// One hop, because the mark is a row pointing at the revision rather than a
/// column on it. Anything rendering lore history can ask this; nothing has to
/// know how synchronisation works to do so.
pub async fn is_repository_originated_pg(
    conn: &mut sqlx::PgConnection,
    revision_id: Uuid,
) -> Result<bool, IncomingError> {
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM lore_pending_incoming_changes
           WHERE applied_revision_id = $1"#,
        revision_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(count > 0)
}

async fn decide(
    conn: &mut sqlx::PgConnection,
    change_id: Uuid,
    status: &str,
    user: Uuid,
    now: chrono::NaiveDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE lore_pending_incoming_changes
         SET status = $2, decided_at = $3, decided_by = $4
         WHERE id = $1",
        change_id,
        status,
        now,
        user,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// An ordinary revision row (FR-025). No repository column, no special kind.
///
/// `restored_from_revision_id` is `None`: this is not a restore of an earlier
/// revision of this entry, it is new text that arrived by another route, and
/// claiming otherwise would make the history say something untrue.
async fn write_revision(
    conn: &mut sqlx::PgConnection,
    lore_entry_id: Uuid,
    body: &str,
    author_id: Uuid,
    now: chrono::NaiveDateTime,
) -> Result<Uuid, sqlx::Error> {
    let revision_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_revisions
             (id, lore_entry_id, content_markdown, author_id, restored_from_revision_id,
              created_at)
         VALUES ($1, $2, $3, $4, NULL, $5)",
        revision_id,
        lore_entry_id,
        body,
        author_id,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok(revision_id)
}

/// Rebuild the entry's outgoing cross-link index for the accepted text.
///
/// `world_lore_links` is a canonical index driving backlinks, so text that
/// arrived this way must be indexed exactly as text typed in the app is; an
/// entry whose backlinks are missing only when its last edit came from the
/// repository is a bug nobody would connect to synchronisation.
///
/// Resolved in the Game Master's view: the repository is the Game Master's,
/// and what it links is what they may see (spec 105 FR-023a).
async fn reindex_links(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    lore_entry_id: Uuid,
    body: &str,
) -> Result<(), sqlx::Error> {
    // Spec 108: through the one path every lore save takes, so links in
    // secrets and infobox fields are tagged here as there.
    crate::markdown::links::reindex_lore_entry_pg(
        conn,
        world_id,
        lore_entry_id,
        body,
        &crate::markdown::links::LinkReader::game_master(),
    )
    .await
}

#[cfg(test)]
#[path = "incoming_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "incoming_schema_tests.rs"]
mod schema_tests;
