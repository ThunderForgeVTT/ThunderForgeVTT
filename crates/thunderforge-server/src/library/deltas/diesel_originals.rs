//! Spec 109: the Diesel originals of [`switch_on`], [`change_entry`] and
//! [`add_entry`], kept only for callers outside area E that still hold a
//! Diesel connection (`users/library_deletion_tests.rs`, area A). Every
//! caller in area E uses the sqlx versions (`book_list::switch_on_pg`,
//! `change_entry_pg`, `add_entry_pg`). Phase 5 deletes this file.
//!
//! The rules that decide anything (who may arrange a table's books, what a
//! change keeps, what an addition holds) are the sqlx side's, shared through
//! [`super::write`]; what is here is the Diesel plumbing around them.

use diesel::prelude::*;
use uuid::Uuid;

use thunderforge_authz::Role;

use crate::auth::world_membership::require_world_member;
use crate::compendium::ContentOrigin;
use crate::library::book_list::{BookListError, BookOnList};
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{compendium_entries, compendiums, world_books, world_entry_deltas, worlds};

use super::write::{addition_content, difference, the_one, whole};
use super::{Content, Delta, DeltaError, DeltaForm};

/// `book_list::require_book_manager`, through Diesel.
fn require_book_manager(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
) -> Result<Uuid, BookListError> {
    let owner = worlds::table
        .filter(worlds::id.eq(world_id))
        .select(worlds::created_by)
        .first::<Uuid>(conn)
        .optional()?
        .ok_or(BookListError::MayNotManageBooks)?;
    let manages = require_world_member(conn, caller, world_id)
        .ok()
        .and_then(|stored| Role::from_stored(&stored))
        .is_some_and(Role::manages_content);
    if manages {
        Ok(owner)
    } else {
        Err(BookListError::MayNotManageBooks)
    }
}

fn system_of_world(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Option<String>, BookListError> {
    worlds::table
        .filter(worlds::id.eq(world_id))
        .select(worlds::game_system_id)
        .first::<Option<String>>(conn)
        .optional()
        .map(Option::flatten)
        .map_err(Into::into)
}

/// `book_list::require_served`, through Diesel: on the list, and still the
/// world's system.
fn require_served(
    conn: &mut PgConnection,
    world_id: Uuid,
    compendium_id: Uuid,
) -> Result<(), BookListError> {
    let book_system = world_books::table
        .inner_join(compendiums::table.on(compendiums::id.eq(world_books::compendium_id)))
        .filter(world_books::world_id.eq(world_id))
        .filter(world_books::compendium_id.eq(compendium_id))
        .select(compendiums::system_id)
        .first::<String>(conn)
        .optional()?
        .ok_or(BookListError::NotOnTheList)?;
    let world_system = system_of_world(conn, world_id)?;
    if world_system.as_deref() != Some(book_system.as_str()) {
        return Err(BookListError::SystemMismatch {
            book_system,
            world_system,
        });
    }
    Ok(())
}

/// The Diesel original of `book_list::switch_on_pg`.
pub fn switch_on(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
) -> Result<BookOnList, BookListError> {
    let owner = require_book_manager(conn, caller, world_id)?;
    refuse_if_paused(conn, world_id).map_err(BookListError::Paused)?;
    // The owner's book, or the refusal that says so: somebody else's and
    // nobody's refuse alike.
    let book: (Uuid, String, Option<String>, String) = compendiums::table
        .filter(compendiums::id.eq(compendium_id))
        .select((
            compendiums::owner_user_id,
            compendiums::system_id,
            compendiums::source_hash,
            compendiums::parser_version,
        ))
        .first::<(Uuid, String, Option<String>, String)>(conn)
        .optional()?
        .filter(|(book_owner, ..)| *book_owner == owner)
        .ok_or(BookListError::NotOnTheOwnersShelf)?;
    let (_, book_system, source_hash, parser_version) = book;
    let world_system = system_of_world(conn, world_id)?;
    if world_system.as_deref() != Some(book_system.as_str()) {
        return Err(BookListError::SystemMismatch {
            book_system,
            world_system,
        });
    }

    diesel::insert_into(world_books::table)
        .values((
            world_books::id.eq(Uuid::now_v7()),
            world_books::world_id.eq(world_id),
            world_books::compendium_id.eq(compendium_id),
            world_books::base_source_hash.eq(&source_hash),
            world_books::base_parser_version.eq(&parser_version),
            world_books::switched_on_by.eq(caller),
        ))
        .on_conflict((world_books::world_id, world_books::compendium_id))
        .do_nothing()
        .execute(conn)?;

    world_books::table
        .filter(world_books::world_id.eq(world_id))
        .filter(world_books::compendium_id.eq(compendium_id))
        .select(BookOnList::as_select())
        .first(conn)
        .map_err(Into::into)
}

fn may_change(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
) -> Result<(), DeltaError> {
    require_book_manager(conn, caller, world_id)?;
    refuse_if_paused(conn, world_id).map_err(BookListError::Paused)?;
    require_served(conn, world_id, compendium_id)?;
    Ok(())
}

fn origin_of_book(conn: &mut PgConnection, compendium_id: Uuid) -> QueryResult<ContentOrigin> {
    compendiums::table
        .filter(compendiums::id.eq(compendium_id))
        .select(compendiums::origin)
        .first(conn)
}

/// The base entries with this identity: their fields and prose.
fn base_with_identity(
    conn: &mut PgConnection,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> QueryResult<Vec<(serde_json::Value, Option<String>)>> {
    compendium_entries::table
        .filter(compendium_entries::compendium_id.eq(compendium_id))
        .filter(compendium_entries::kind.eq(kind))
        .filter(compendium_entries::name.eq(name))
        .select((
            compendium_entries::field_values,
            compendium_entries::prose_text,
        ))
        .load(conn)
}

fn held_over(
    conn: &mut PgConnection,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> QueryResult<Option<Delta>> {
    world_entry_deltas::table
        .filter(world_entry_deltas::world_id.eq(world_id))
        .filter(world_entry_deltas::compendium_id.eq(compendium_id))
        .filter(world_entry_deltas::kind.eq(kind))
        .filter(world_entry_deltas::name.eq(name))
        .select(Delta::as_select())
        .first(conn)
        .optional()
}

fn remove_held(
    conn: &mut PgConnection,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
) -> QueryResult<Option<Delta>> {
    diesel::delete(
        world_entry_deltas::table
            .filter(world_entry_deltas::world_id.eq(world_id))
            .filter(world_entry_deltas::compendium_id.eq(compendium_id))
            .filter(world_entry_deltas::kind.eq(kind))
            .filter(world_entry_deltas::name.eq(name)),
    )
    .returning(Delta::as_select())
    .get_result(conn)
    .optional()
}

#[allow(clippy::too_many_arguments)]
fn upsert(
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
    diesel::insert_into(world_entry_deltas::table)
        .values((
            world_entry_deltas::id.eq(Uuid::now_v7()),
            world_entry_deltas::world_id.eq(world_id),
            world_entry_deltas::compendium_id.eq(compendium_id),
            world_entry_deltas::kind.eq(kind),
            world_entry_deltas::name.eq(name),
            world_entry_deltas::form.eq(form),
            world_entry_deltas::origin.eq(form.origin_over(book_origin)),
            world_entry_deltas::field_values.eq(&field_values),
            world_entry_deltas::prose_text.eq(&prose_text),
            world_entry_deltas::changed_by.eq(Some(caller)),
        ))
        .on_conflict((
            world_entry_deltas::world_id,
            world_entry_deltas::compendium_id,
            world_entry_deltas::kind,
            world_entry_deltas::name,
        ))
        .do_update()
        .set((
            world_entry_deltas::form.eq(form),
            world_entry_deltas::field_values.eq(&field_values),
            world_entry_deltas::prose_text.eq(&prose_text),
            world_entry_deltas::changed_by.eq(Some(caller)),
            world_entry_deltas::updated_at.eq(diesel::dsl::now),
        ))
        .returning(Delta::as_select())
        .get_result(conn)
        .map_err(Into::into)
}

/// The Diesel original of `change_entry_pg`.
pub fn change_entry(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<Option<Delta>, DeltaError> {
    may_change(conn, caller, world_id, compendium_id)?;

    conn.transaction(|conn| {
        let held = held_over(conn, world_id, compendium_id, kind, name)?;
        let base = base_with_identity(conn, compendium_id, kind, name)?;

        if base.is_empty()
            && let Some(addition) = held.clone().filter(|held| held.form == DeltaForm::Added)
        {
            let (field_values, prose_text) = addition_content(&addition, content)?;
            return diesel::update(
                world_entry_deltas::table.filter(world_entry_deltas::id.eq(addition.id)),
            )
            .set((
                world_entry_deltas::field_values.eq(Some(field_values)),
                world_entry_deltas::prose_text.eq(prose_text),
                world_entry_deltas::changed_by.eq(Some(caller)),
                world_entry_deltas::updated_at.eq(diesel::dsl::now),
            ))
            .returning(Delta::as_select())
            .get_result(conn)
            .map(Some)
            .map_err(Into::into);
        }
        let (base_fields, base_prose) = the_one(base, kind, name)?;
        let (field_values, prose_text) = difference(
            &base_fields,
            base_prose.as_deref(),
            held.as_ref(),
            content,
            name,
        )?;

        if field_values.is_none() && prose_text.is_none() {
            remove_held(conn, world_id, compendium_id, kind, name)?;
            return Ok(None);
        }

        let book_origin = origin_of_book(conn, compendium_id)?;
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
        .map(Some)
    })
}

/// The Diesel original of `add_entry_pg`.
pub fn add_entry(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
    compendium_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<Delta, DeltaError> {
    may_change(conn, caller, world_id, compendium_id)?;
    if kind.trim().is_empty() || name.trim().is_empty() {
        return Err(DeltaError::Unnamed);
    }

    conn.transaction(|conn| {
        if !base_with_identity(conn, compendium_id, kind, name)?.is_empty() {
            return Err(DeltaError::AlreadyInTheBook {
                kind: kind.to_string(),
                name: name.to_string(),
            });
        }
        if held_over(conn, world_id, compendium_id, kind, name)?.is_some() {
            return Err(DeltaError::AlreadyAdded {
                kind: kind.to_string(),
                name: name.to_string(),
            });
        }
        let kept: Option<String> = world_entry_deltas::table
            .filter(world_entry_deltas::world_id.eq(world_id))
            .filter(world_entry_deltas::compendium_id.is_null())
            .filter(world_entry_deltas::kind.eq(kind))
            .filter(world_entry_deltas::name.eq(name))
            .select(world_entry_deltas::written_beside_title)
            .first::<Option<String>>(conn)
            .optional()?
            .flatten();
        if let Some(title) = kept {
            return Err(DeltaError::AlreadyWrittenHere {
                kind: kind.to_string(),
                name: name.to_string(),
                book_title: title,
            });
        }

        let (field_values, prose_text) = whole(content)?;
        let book_origin = origin_of_book(conn, compendium_id)?;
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
    })
}
