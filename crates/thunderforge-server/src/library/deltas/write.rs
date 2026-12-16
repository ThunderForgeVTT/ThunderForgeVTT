//! Writing a world's deltas: change, hide, add, restore (spec 050 FR-020 to
//! FR-024).
//!
//! Split from [`super`] so the rule for what a world *reads* and the rules
//! for what may be *written* can each be read whole. Every write here passes
//! the same two gates — who may change a table's books, and whether the book
//! is one the world is reading — and computes origin from the form rather
//! than taking it from a caller.

use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::compendium::ContentOrigin;
use crate::compendium::store::StoredEntry;

use super::{Content, Delta, DeltaError, DeltaForm, book_list};
use crate::library::book_list::BookListError;
use crate::play_pause::gate::refuse_if_paused_pg;

/// Change what an entry says in this world (FR-020, FR-023).
///
/// Only what differs from the book is kept. Fields named here are laid over
/// any change already held; a field set back to exactly what the book says
/// drops out of the delta; and a change that leaves nothing different removes
/// the delta altogether, so "changed" never marks an entry identical to its
/// book. Changing a hidden entry shows it again, changed.
///
/// An addition is changed through here too — it has no book entry, so what
/// it holds is simply replaced.
///
/// Returns the delta as it now stands, or `None` when nothing differs.
///
/// Spec 109: the sqlx version; the Diesel original, `change_entry`, stays in
/// `diesel_originals` until Phase 5 for callers outside area E.
pub async fn change_entry_pg(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<Option<Delta>, DeltaError> {
    may_change(conn, caller, world_id, compendium_id).await?;

    let mut tx = conn.begin().await?;
    let changed = change_within(
        &mut tx,
        caller,
        world_id,
        compendium_id,
        kind,
        name,
        content,
    )
    .await?;
    tx.commit().await?;
    Ok(changed)
}

/// [`change_entry_pg`]'s transaction body.
async fn change_within(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<Option<Delta>, DeltaError> {
    {
        let held = held_over(conn, world_id, compendium_id, kind, name).await?;
        let base = base_with_identity(conn, compendium_id, kind, name).await?;

        if base.is_empty()
            && let Some(addition) = held.clone().filter(|held| held.form == DeltaForm::Added)
        {
            return change_addition(conn, caller, addition, content)
                .await
                .map(Some);
        }
        let base = the_one(base, kind, name)?;

        let (field_values, prose_text) = difference(
            &base.field_values,
            base.prose_text.as_deref(),
            held.as_ref(),
            content,
            name,
        )?;

        if field_values.is_none() && prose_text.is_none() {
            remove_held(conn, world_id, compendium_id, kind, name).await?;
            return Ok(None);
        }

        let book_origin = origin_of_book(conn, compendium_id).await?;
        upsert(
            conn,
            caller,
            world_id,
            compendium_id,
            kind,
            name,
            DeltaForm::Changed,
            book_origin,
            field_values,
            prose_text,
        )
        .await
        .map(Some)
    }
}

/// Stop showing an entry in this world, leaving it in the book and in every
/// other world (FR-021).
///
/// Any change already held over it goes: a hidden entry holds no content, so
/// restoring it brings back the book's entry rather than a half-remembered
/// edit.
pub async fn hide_entry(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> Result<Delta, DeltaError> {
    may_change(conn, caller, world_id, compendium_id).await?;

    let mut tx = conn.begin().await?;
    let base = base_with_identity(&mut tx, compendium_id, kind, name).await?;
    the_one(base, kind, name)?;
    let book_origin = origin_of_book(&mut tx, compendium_id).await?;
    let hidden = upsert(
        &mut tx,
        caller,
        world_id,
        compendium_id,
        kind,
        name,
        DeltaForm::Hidden,
        book_origin,
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(hidden)
}

/// Write an entry into this world beside the book (FR-021, FR-052a).
///
/// Authored, always, and not because a caller said so: [`DeltaForm::Added`]
/// has one origin and the database refuses any other.
///
/// Spec 109: the sqlx version; the Diesel original, `add_entry`, stays in
/// `diesel_originals` until Phase 5 for callers outside area E.
pub async fn add_entry_pg(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<Delta, DeltaError> {
    may_change(conn, caller, world_id, compendium_id).await?;
    if kind.trim().is_empty() || name.trim().is_empty() {
        return Err(DeltaError::Unnamed);
    }

    let mut tx = conn.begin().await?;
    let added = add_within(
        &mut tx,
        caller,
        world_id,
        compendium_id,
        kind,
        name,
        content,
    )
    .await?;
    tx.commit().await?;
    Ok(added)
}

/// [`add_entry_pg`]'s transaction body.
async fn add_within(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<Delta, DeltaError> {
    {
        if !base_with_identity(conn, compendium_id, kind, name)
            .await?
            .is_empty()
        {
            return Err(DeltaError::AlreadyInTheBook {
                kind: kind.to_string(),
                name: name.to_string(),
            });
        }
        if held_over(conn, world_id, compendium_id, kind, name)
            .await?
            .is_some()
        {
            return Err(DeltaError::AlreadyAdded {
                kind: kind.to_string(),
                name: name.to_string(),
            });
        }
        // A kept addition from a book that has left the shelf is this table's
        // own writing under that kind and name. A new addition with the same
        // identity beside a different book — a re-import of the same file
        // included — would be two entries this table cannot tell apart, which
        // is the ambiguity FR-025a refuses in a base. Refused, not merged: the
        // kept one is edited or removed on purpose, never absorbed.
        if let Some(title) = kept_from_a_removed_book(conn, world_id, kind, name).await? {
            return Err(DeltaError::AlreadyWrittenHere {
                kind: kind.to_string(),
                name: name.to_string(),
                book_title: title,
            });
        }

        let (field_values, prose_text) = whole(content)?;
        let book_origin = origin_of_book(conn, compendium_id).await?;
        upsert(
            conn,
            caller,
            world_id,
            compendium_id,
            kind,
            name,
            DeltaForm::Added,
            book_origin,
            Some(field_values),
            prose_text,
        )
        .await
    }
}

/// Put an entry back as the book has it (FR-024) — or, for an addition, take
/// it out of the world.
///
/// An addition whose book is switched off can still be taken out: it is the
/// world's own writing and stays until somebody removes it (decision 5), so
/// there must be a way to remove it that does not require switching a book
/// back on first. A change or hide over a switched-off book cannot exist to be
/// restored — the database took it with the book.
///
/// Returns the delta that was removed, so a caller can say what went.
pub async fn restore_entry(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> Result<Delta, DeltaError> {
    book_list::require_book_manager(conn, caller, world_id).await?;
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(BookListError::Paused)?;
    let held = held_over(conn, world_id, compendium_id, kind, name).await?;
    let orphaned_addition = held
        .as_ref()
        .is_some_and(|held| held.form == DeltaForm::Added)
        && matches!(
            book_list::require_served(conn, world_id, compendium_id).await,
            Err(BookListError::NotOnTheList)
        );
    if !orphaned_addition {
        book_list::require_served(conn, world_id, compendium_id).await?;
    }
    remove_held(conn, world_id, compendium_id, kind, name)
        .await?
        .ok_or_else(|| DeltaError::NothingToRestore {
            kind: kind.to_string(),
            name: name.to_string(),
        })
}

/// Both gates a change passes: the caller is trusted with this table's books
/// (FR-020a), and the book is one this world is reading (FR-042).
async fn may_change(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
) -> Result<(), DeltaError> {
    book_list::require_book_manager(conn, caller, world_id).await?;
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(BookListError::Paused)?;
    book_list::require_served(conn, world_id, compendium_id).await?;
    Ok(())
}

pub(super) async fn origin_of_book(
    conn: &mut PgConnection,
    compendium_id: Uuid,
) -> Result<ContentOrigin, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT origin AS "origin: ContentOrigin" FROM compendiums WHERE id = $1"#,
        compendium_id
    )
    .fetch_one(&mut *conn)
    .await
}

async fn base_with_identity(
    conn: &mut PgConnection,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> Result<Vec<StoredEntry>, sqlx::Error> {
    sqlx::query_as!(
        StoredEntry,
        "SELECT id, compendium_id, kind, name, name_uncertain, page, field_values,
                prose_text, suspect, extras, created_at
         FROM compendium_entries
         WHERE compendium_id = $1 AND kind = $2 AND name = $3",
        compendium_id,
        kind,
        name
    )
    .fetch_all(&mut *conn)
    .await
}

/// The base entry a delta may attach to, or the refusal (FR-025, FR-025a).
pub(super) fn the_one<T>(mut base: Vec<T>, kind: &str, name: &str) -> Result<T, DeltaError> {
    match base.len() {
        0 => Err(DeltaError::NoSuchEntry {
            kind: kind.to_string(),
            name: name.to_string(),
        }),
        1 => Ok(base.remove(0)),
        count => Err(DeltaError::Ambiguous {
            kind: kind.to_string(),
            name: name.to_string(),
            count,
        }),
    }
}

async fn held_over(
    conn: &mut PgConnection,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> Result<Option<Delta>, sqlx::Error> {
    sqlx::query_as!(
        Delta,
        r#"SELECT id, world_id, compendium_id, kind, name,
                  form AS "form: DeltaForm", origin AS "origin: ContentOrigin",
                  field_values, prose_text, changed_by, created_at, updated_at,
                  written_beside_title
           FROM world_entry_deltas
           WHERE world_id = $1 AND compendium_id = $2 AND kind = $3 AND name = $4
           LIMIT 1"#,
        world_id,
        compendium_id,
        kind,
        name
    )
    .fetch_optional(&mut *conn)
    .await
}

async fn remove_held(
    conn: &mut PgConnection,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> Result<Option<Delta>, sqlx::Error> {
    sqlx::query_as!(
        Delta,
        r#"DELETE FROM world_entry_deltas
           WHERE world_id = $1 AND compendium_id = $2 AND kind = $3 AND name = $4
           RETURNING id, world_id, compendium_id, kind, name,
                     form AS "form: DeltaForm", origin AS "origin: ContentOrigin",
                     field_values, prose_text, changed_by, created_at, updated_at,
                     written_beside_title"#,
        world_id,
        compendium_id,
        kind,
        name
    )
    .fetch_optional(&mut *conn)
    .await
}

/// An addition's content, whole.
pub(super) fn whole(content: Content) -> Result<(serde_json::Value, Option<String>), DeltaError> {
    Ok(match content {
        Content::Fields(fields) => (
            serde_json::to_value(&fields).map_err(|e| DeltaError::Unstorable(e.to_string()))?,
            None,
        ),
        Content::Prose(text) => (serde_json::json!({}), Some(text)),
    })
}

/// Replace what an addition holds. There is no book to differ from, so the
/// fields named are laid over the addition's own and prose is replaced.
async fn change_addition(
    conn: &mut PgConnection,
    caller: Uuid,
    addition: Delta,
    content: Content,
) -> Result<Delta, DeltaError> {
    let (field_values, prose_text) = addition_content(&addition, content)?;
    sqlx::query_as!(
        Delta,
        r#"UPDATE world_entry_deltas
           SET field_values = $2, prose_text = $3, changed_by = $4, updated_at = now()
           WHERE id = $1
           RETURNING id, world_id, compendium_id, kind, name,
                     form AS "form: DeltaForm", origin AS "origin: ContentOrigin",
                     field_values, prose_text, changed_by, created_at, updated_at,
                     written_beside_title"#,
        addition.id,
        field_values,
        prose_text,
        caller
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(Into::into)
}

/// Write a delta over an identity, replacing whatever this world held there.
///
/// The origin is computed here from the form, never taken from a caller; the
/// trigger checks it again. An update never names `origin`, so a change can
/// never become an addition in place — the trigger would refuse it, and this
/// function gives it nothing to try with.
#[allow(clippy::too_many_arguments)]
async fn upsert(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    form: DeltaForm,
    book_origin: ContentOrigin,
    field_values: Option<serde_json::Value>,
    prose_text: Option<String>,
) -> Result<Delta, DeltaError> {
    sqlx::query_as!(
        Delta,
        r#"INSERT INTO world_entry_deltas
               (id, world_id, compendium_id, kind, name, form, origin,
                field_values, prose_text, changed_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
           ON CONFLICT (world_id, compendium_id, kind, name) DO UPDATE
           SET form = EXCLUDED.form, field_values = EXCLUDED.field_values,
               prose_text = EXCLUDED.prose_text, changed_by = EXCLUDED.changed_by,
               updated_at = now()
           RETURNING id, world_id, compendium_id, kind, name,
                     form AS "form: DeltaForm", origin AS "origin: ContentOrigin",
                     field_values, prose_text, changed_by, created_at, updated_at,
                     written_beside_title"#,
        Uuid::now_v7(),
        world_id,
        compendium_id,
        kind,
        name,
        form as DeltaForm,
        form.origin_over(book_origin) as ContentOrigin,
        field_values,
        prose_text,
        caller
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(Into::into)
}

/// The title of the removed book beside which this world kept an addition of
/// this kind and name, if it did.
async fn kept_from_a_removed_book(
    conn: &mut PgConnection,
    world_id: Uuid,
    kind: &str,
    name: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT written_beside_title FROM world_entry_deltas
         WHERE world_id = $1 AND compendium_id IS NULL AND kind = $2 AND name = $3
         LIMIT 1",
        world_id,
        kind,
        name
    )
    .fetch_optional(&mut *conn)
    .await
    .map(Option::flatten)
}

/// Remove an addition this world kept after its book was switched off or
/// removed (decision 5), by the addition's id.
///
/// By id rather than by book, kind and name, because an addition whose book
/// was removed has no book to address it by. Only additions: a change or a
/// hide is restored on its book's page, and an id naming one is refused as
/// nothing to remove here rather than removed by a side door.
pub async fn remove_kept_addition(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    addition_id: Uuid,
) -> Result<Delta, DeltaError> {
    book_list::require_book_manager(conn, caller, world_id).await?;
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(BookListError::Paused)?;
    sqlx::query_as!(
        Delta,
        r#"DELETE FROM world_entry_deltas
           WHERE id = $1 AND world_id = $2 AND form = $3
           RETURNING id, world_id, compendium_id, kind, name,
                     form AS "form: DeltaForm", origin AS "origin: ContentOrigin",
                     field_values, prose_text, changed_by, created_at, updated_at,
                     written_beside_title"#,
        addition_id,
        world_id,
        DeltaForm::Added as DeltaForm
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(DeltaError::NoSuchAddition)
}

/// What a change to a book entry keeps: only what differs from the book
/// (FR-023), laid over any change already `held`. Shared with the Diesel
/// original (spec 109) so the rule is written once.
pub(super) fn difference(
    base_fields: &serde_json::Value,
    base_prose: Option<&str>,
    held: Option<&Delta>,
    content: Content,
    name: &str,
) -> Result<(Option<serde_json::Value>, Option<String>), DeltaError> {
    Ok(match content {
        Content::Fields(fields) => {
            if base_prose.is_some() {
                return Err(DeltaError::ProseHasNoFields {
                    name: name.to_string(),
                });
            }
            let mut differing = match held {
                Some(held) if held.form == DeltaForm::Changed => held
                    .field_values
                    .as_ref()
                    .and_then(|values| values.as_object().cloned())
                    .unwrap_or_default(),
                _ => serde_json::Map::new(),
            };
            for (field, value) in fields {
                let value = serde_json::to_value(&value)
                    .map_err(|e| DeltaError::Unstorable(e.to_string()))?;
                differing.insert(field, value);
            }
            // FR-023: what matches the book is not a difference.
            differing.retain(|field, value| base_fields.get(field) != Some(value));
            (
                (!differing.is_empty()).then_some(serde_json::Value::Object(differing)),
                None,
            )
        }
        Content::Prose(text) => {
            if base_prose.is_none() {
                return Err(DeltaError::FieldsHaveNoProse {
                    name: name.to_string(),
                });
            }
            let differs = base_prose != Some(text.as_str());
            (None, differs.then_some(text))
        }
    })
}

/// What an addition holds after `content` is laid over it. There is no book
/// to differ from, so the fields named are laid over the addition's own and
/// prose is replaced. Shared with the Diesel original (spec 109).
pub(super) fn addition_content(
    addition: &Delta,
    content: Content,
) -> Result<(serde_json::Value, Option<String>), DeltaError> {
    let is_prose = addition.prose_text.is_some();
    Ok(match content {
        Content::Fields(fields) => {
            if is_prose {
                return Err(DeltaError::ProseHasNoFields {
                    name: addition.name.clone(),
                });
            }
            let mut held = addition
                .field_values
                .as_ref()
                .and_then(|values| values.as_object().cloned())
                .unwrap_or_default();
            for (field, value) in fields {
                held.insert(
                    field,
                    serde_json::to_value(&value)
                        .map_err(|e| DeltaError::Unstorable(e.to_string()))?,
                );
            }
            (serde_json::Value::Object(held), None)
        }
        Content::Prose(text) => {
            let has_fields = addition
                .field_values
                .as_ref()
                .and_then(|values| values.as_object())
                .is_some_and(|values| !values.is_empty());
            if has_fields {
                return Err(DeltaError::FieldsHaveNoProse {
                    name: addition.name.clone(),
                });
            }
            (serde_json::json!({}), Some(text))
        }
    })
}
