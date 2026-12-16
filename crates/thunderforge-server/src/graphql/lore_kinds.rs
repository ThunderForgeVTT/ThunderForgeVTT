//! Spec 108 US3: the facts at a glance. A world's lore kinds (built in and
//! its own), an entry's kind and field values, and the infobox a reader
//! sees: values rendered with their links, Game-Master-only fields left out
//! for everyone else.

use async_graphql::{
    Context, Error, ErrorExtensions, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::lore_kinds::{
    Kind, KindField, MAX_VALUE_CHARS, kind_in_world, kinds_of_world, tidy_fields,
};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{world_lore_entries, world_lore_kinds};
use crate::state::AppState;

/// One fact a kind asks for.
#[derive(SimpleObject, InputObject, Debug, Clone)]
#[graphql(name = "LoreKindField", input_name = "LoreKindFieldInput")]
pub struct GraphQLLoreKindField {
    /// Made from the label when left empty.
    #[graphql(default)]
    pub key: String,
    pub label: String,
    /// Shown only to whoever runs the world.
    #[graphql(default)]
    pub gm_only: bool,
}

impl From<KindField> for GraphQLLoreKindField {
    fn from(f: KindField) -> Self {
        Self {
            key: f.key,
            label: f.label,
            gm_only: f.gm_only,
        }
    }
}

impl From<GraphQLLoreKindField> for KindField {
    fn from(f: GraphQLLoreKindField) -> Self {
        Self {
            key: f.key,
            label: f.label,
            gm_only: f.gm_only,
        }
    }
}

/// A kind of lore entry and the facts it asks for.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "LoreKind")]
pub struct GraphQLLoreKind {
    /// A built-in key (`location`) or a custom kind's id.
    pub key: String,
    /// A custom kind's id, to change or delete it by; none for a built-in.
    pub id: Option<Uuid>,
    pub name: String,
    pub built_in: bool,
    pub fields: Vec<GraphQLLoreKindField>,
}

impl GraphQLLoreKind {
    /// The kind as `viewer` sees it: Game-Master-only fields left out for
    /// anyone who does not run the world.
    fn seen(kind: Kind, runs_world: bool) -> Self {
        Self {
            id: Uuid::parse_str(&kind.key).ok(),
            key: kind.key,
            name: kind.name,
            built_in: kind.built_in,
            fields: kind
                .fields
                .into_iter()
                .filter(|f| runs_world || !f.gm_only)
                .map(GraphQLLoreKindField::from)
                .collect(),
        }
    }
}

/// One row of an infobox.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreInfoboxRow {
    pub key: String,
    pub label: String,
    /// The value as written, for the editor.
    pub value: String,
    /// The value rendered, links resolved for this reader.
    pub html: String,
    pub gm_only: bool,
    /// The kind no longer asks for it; kept until cleared (FR-025).
    pub retired: bool,
}

/// An entry's infobox as one reader sees it.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreInfobox {
    pub kind: GraphQLLoreKind,
    pub rows: Vec<LoreInfoboxRow>,
}

/// One value to set; an empty value clears it.
#[derive(InputObject, Debug, Clone)]
pub struct LoreFieldValueInput {
    pub key: String,
    pub value: String,
}

#[derive(InputObject, Debug, Clone)]
pub struct SetLoreEntryKindInput {
    pub lore_entry_id: Uuid,
    /// A kind's key; null takes the kind away (values are kept).
    pub kind: Option<String>,
    /// Values to set or clear; values not named are kept.
    #[graphql(default)]
    pub values: Vec<LoreFieldValueInput>,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn only_the_gm() -> Error {
    Error::new("Only whoever runs the world shapes its kinds of lore")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

async fn blocking<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&mut PgConnection) -> GraphQLResult<T> + Send + 'static,
) -> GraphQLResult<T> {
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || f(&mut conn))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
}

fn tidy_name(name: &str) -> GraphQLResult<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > 60 {
        return Err(Error::new(
            "A kind's name needs at least one character and at most 60",
        ));
    }
    if crate::lore_kinds::built_ins()
        .iter()
        .any(|k| k.name.eq_ignore_ascii_case(&name))
    {
        return Err(Error::new(format!(
            "\"{name}\" is a kind every world already has"
        )));
    }
    Ok(name)
}

fn name_taken(
    conn: &mut PgConnection,
    world_id: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> GraphQLResult<()> {
    let lowered = name.to_lowercase();
    let clash = world_lore_kinds::table
        .filter(world_lore_kinds::world_id.eq(world_id))
        .select((world_lore_kinds::id, world_lore_kinds::name))
        .load::<(Uuid, String)>(conn)
        .map_err(database)?
        .into_iter()
        .any(|(id, n)| Some(id) != except && n.to_lowercase() == lowered);
    if clash {
        return Err(Error::new(format!(
            "This world already has a kind called \"{name}\""
        )));
    }
    Ok(())
}

/// Testable core of `worldLoreKinds`.
pub fn world_lore_kinds_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreKind>> {
    let runs = viewer.runs_world(conn, world_id);
    Ok(kinds_of_world(conn, world_id)
        .map_err(database)?
        .into_iter()
        .map(|k| GraphQLLoreKind::seen(k, runs))
        .collect())
}

/// Testable core of `createLoreKind`.
pub fn create_lore_kind_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    name: &str,
    fields: Vec<GraphQLLoreKindField>,
) -> GraphQLResult<GraphQLLoreKind> {
    if !viewer.runs_world(conn, world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, world_id).map_err(Error::from)?;
    let name = tidy_name(name)?;
    name_taken(conn, world_id, &name, None)?;
    let fields =
        tidy_fields(fields.into_iter().map(KindField::from).collect()).map_err(Error::new)?;
    let id = Uuid::now_v7();
    diesel::insert_into(world_lore_kinds::table)
        .values((
            world_lore_kinds::id.eq(id),
            world_lore_kinds::world_id.eq(world_id),
            world_lore_kinds::name.eq(&name),
            world_lore_kinds::fields.eq(serde_json::to_value(&fields).map_err(database)?),
            world_lore_kinds::created_by.eq(viewer.user_id),
        ))
        .execute(conn)
        .map_err(database)?;
    Ok(GraphQLLoreKind::seen(
        crate::lore_kinds::from_row(id, name, serde_json::to_value(&fields).map_err(database)?),
        true,
    ))
}

fn custom_kind_world(conn: &mut PgConnection, id: Uuid) -> GraphQLResult<Uuid> {
    world_lore_kinds::table
        .find(id)
        .select(world_lore_kinds::world_id)
        .first::<Uuid>(conn)
        .optional()
        .map_err(database)?
        .ok_or_else(|| Error::new("No such kind; the built-in kinds cannot be changed"))
}

/// Testable core of `updateLoreKind`. Values of a field taken away are
/// kept on their entries until cleared (FR-025).
pub fn update_lore_kind_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
    name: Option<String>,
    fields: Option<Vec<GraphQLLoreKindField>>,
) -> GraphQLResult<GraphQLLoreKind> {
    let world_id = custom_kind_world(conn, id)?;
    if !viewer.runs_world(conn, world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, world_id).map_err(Error::from)?;
    if let Some(name) = name {
        let name = tidy_name(&name)?;
        name_taken(conn, world_id, &name, Some(id))?;
        diesel::update(world_lore_kinds::table.find(id))
            .set(world_lore_kinds::name.eq(name))
            .execute(conn)
            .map_err(database)?;
    }
    if let Some(fields) = fields {
        let fields =
            tidy_fields(fields.into_iter().map(KindField::from).collect()).map_err(Error::new)?;
        diesel::update(world_lore_kinds::table.find(id))
            .set(world_lore_kinds::fields.eq(serde_json::to_value(&fields).map_err(database)?))
            .execute(conn)
            .map_err(database)?;
    }
    diesel::update(world_lore_kinds::table.find(id))
        .set(world_lore_kinds::updated_at.eq(Utc::now()))
        .execute(conn)
        .map_err(database)?;
    let kind = kind_in_world(conn, world_id, &id.to_string())
        .map_err(database)?
        .ok_or_else(|| Error::new("No such kind"))?;
    // Which fields are the Game Master's may have changed: links in them
    // are counted again.
    reindex_entries_of_kind(conn, world_id, &kind.key)?;
    Ok(GraphQLLoreKind::seen(kind, true))
}

/// Testable core of `deleteLoreKind`. Its entries keep their values and
/// lose only the kind.
pub fn delete_lore_kind_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
) -> GraphQLResult<bool> {
    let world_id = custom_kind_world(conn, id)?;
    if !viewer.runs_world(conn, world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, world_id).map_err(Error::from)?;
    let key = id.to_string();
    conn.transaction(|conn| -> QueryResult<()> {
        diesel::update(
            world_lore_entries::table
                .filter(world_lore_entries::world_id.eq(world_id))
                .filter(world_lore_entries::kind.eq(&key)),
        )
        .set(world_lore_entries::kind.eq(None::<String>))
        .execute(conn)?;
        diesel::delete(world_lore_kinds::table.find(id)).execute(conn)?;
        Ok(())
    })
    .map_err(database)?;
    // With no kind, every value counts as the Game Master's.
    let entries = world_lore_entries::table
        .filter(world_lore_entries::world_id.eq(world_id))
        .filter(world_lore_entries::field_values.ne(serde_json::json!({})))
        .filter(world_lore_entries::kind.is_null())
        .select((world_lore_entries::id, world_lore_entries::content))
        .load::<(Uuid, String)>(conn)
        .map_err(database)?;
    for (entry, content) in entries {
        crate::markdown::links::reindex_lore_entry(
            conn,
            world_id,
            entry,
            &content,
            &crate::markdown::links::LinkReader::game_master(),
        )
        .map_err(database)?;
    }
    Ok(true)
}

fn reindex_entries_of_kind(
    conn: &mut PgConnection,
    world_id: Uuid,
    key: &str,
) -> GraphQLResult<()> {
    let entries = world_lore_entries::table
        .filter(world_lore_entries::world_id.eq(world_id))
        .filter(world_lore_entries::kind.eq(key))
        .select((world_lore_entries::id, world_lore_entries::content))
        .load::<(Uuid, String)>(conn)
        .map_err(database)?;
    for (entry, content) in entries {
        crate::markdown::links::reindex_lore_entry(
            conn,
            world_id,
            entry,
            &content,
            &crate::markdown::links::LinkReader::game_master(),
        )
        .map_err(database)?;
    }
    Ok(())
}

/// Testable core of `setLoreEntryKind`, for an editor of the entry. A
/// writer who does not run the world can neither see nor change a
/// Game-Master-only value; theirs are merged around it.
pub fn set_lore_entry_kind_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    input: SetLoreEntryKindInput,
) -> GraphQLResult<LoreEntry> {
    let entry = world_lore_entries::table
        .find(input.lore_entry_id)
        .select(LoreEntry::as_select())
        .first::<LoreEntry>(conn)
        .optional()
        .map_err(database)?
        .ok_or_else(|| Error::new("lore entry not found"))?;
    refuse_if_paused(conn, entry.world_id).map_err(Error::from)?;
    let runs = viewer.runs_world(conn, entry.world_id);
    let kind = match &input.kind {
        Some(key) => Some(
            kind_in_world(conn, entry.world_id, key)
                .map_err(database)?
                .ok_or_else(|| Error::new("No such kind in this world"))?,
        ),
        None => None,
    };
    let mut values = entry.field_values.as_object().cloned().unwrap_or_default();
    let protected = |key: &str| -> bool {
        // A value the writer cannot see: a Game-Master-only field, or one
        // the kind no longer asks for.
        !runs
            && kind
                .as_ref()
                .is_none_or(|k| k.fields.iter().all(|f| f.key != key || f.gm_only))
    };
    for item in input.values {
        let key = item.key.trim().to_owned();
        if key.is_empty() {
            continue;
        }
        if protected(&key) {
            return Err(Error::new(format!(
                "\"{key}\" is the Game Master's to fill in"
            )));
        }
        if item.value.chars().count() > MAX_VALUE_CHARS {
            return Err(Error::new(format!(
                "A value holds at most {MAX_VALUE_CHARS} characters"
            )));
        }
        let value = item.value.trim();
        if value.is_empty() {
            values.remove(&key);
        } else {
            values.insert(key, serde_json::Value::String(value.to_owned()));
        }
    }
    diesel::update(world_lore_entries::table.find(entry.id))
        .set((
            world_lore_entries::kind.eq(input.kind.as_deref()),
            world_lore_entries::field_values.eq(serde_json::Value::Object(values)),
            world_lore_entries::updated_at.eq(Utc::now().naive_utc()),
        ))
        .execute(conn)
        .map_err(database)?;
    let writer = crate::markdown::links::LinkReader::for_viewer(conn, *viewer, entry.world_id)
        .map_err(database)?;
    crate::markdown::links::reindex_lore_entry(
        conn,
        entry.world_id,
        entry.id,
        &entry.content,
        &writer,
    )
    .map_err(database)?;
    world_lore_entries::table
        .find(entry.id)
        .select(LoreEntry::as_select())
        .first::<LoreEntry>(conn)
        .map_err(database)
}

/// The entry's infobox as the caller sees it; `None` without a kind and
/// without values the caller may see.
pub async fn infobox_for_caller(
    ctx: &Context<'_>,
    entry: &GraphQLLoreEntry,
) -> GraphQLResult<Option<LoreInfobox>> {
    if entry.kind.is_none() && entry.field_values.as_object().is_none_or(|m| m.is_empty()) {
        return Ok(None);
    }
    let state = app_state(ctx)?;
    let viewer = crate::auth::viewer::viewer_for(ctx, entry.world_id).await?;
    let world_id = entry.world_id;
    let kind_key = entry.kind.clone();
    let values = entry.field_values.clone();
    let (kind, runs, rows) = blocking(state, move |conn| {
        let runs = viewer.runs_world(conn, world_id);
        let kind = match &kind_key {
            Some(key) => kind_in_world(conn, world_id, key).map_err(database)?,
            None => None,
        };
        let rows = crate::lore_kinds::values_with_sight(kind.as_ref(), &values);
        Ok((kind, runs, rows))
    })
    .await?;
    let Some(kind) = kind.or_else(|| {
        runs.then(|| Kind {
            key: String::new(),
            name: "Kept values".to_owned(),
            built_in: false,
            fields: Vec::new(),
        })
    }) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for (key, value, gm_only) in rows {
        if gm_only && !runs {
            continue;
        }
        let field = kind.fields.iter().find(|f| f.key == key);
        let html = crate::graphql::queries::lore::render_lore_content(
            ctx,
            world_id,
            &value,
            crate::graphql::queries::lore::LinksFrom::Stored(
                crate::markdown::links::LinkSource::LoreEntry(entry.id),
            ),
            false,
        )
        .await?;
        out.push(LoreInfoboxRow {
            label: field
                .map(|f| f.label.clone())
                .unwrap_or_else(|| key.clone()),
            retired: field.is_none(),
            key,
            value,
            html,
            gm_only,
        });
    }
    if out.is_empty() && entry.kind.is_none() {
        return Ok(None);
    }
    Ok(Some(LoreInfobox {
        kind: GraphQLLoreKind::seen(kind, runs),
        rows: out,
    }))
}

#[derive(Default)]
pub struct LoreKindsQuery;

#[Object]
impl LoreKindsQuery {
    /// The kinds of lore entry a world may use: the built-ins, then its
    /// own. Game-Master-only fields are listed only for whoever runs it.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_lore_kinds(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLLoreKind>> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        crate::graphql::require_visible_world(
            app_state(ctx)?,
            viewer.user_id,
            viewer.is_admin,
            world_id,
        )
        .await?;
        blocking(app_state(ctx)?, move |conn| {
            world_lore_kinds_sync(conn, &viewer, world_id)
        })
        .await
    }
}

#[derive(Default)]
pub struct LoreKindsMutation;

#[Object]
impl LoreKindsMutation {
    /// Add a kind of lore entry to a world, with the facts it asks for.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn create_lore_kind(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        name: String,
        fields: Vec<GraphQLLoreKindField>,
    ) -> GraphQLResult<GraphQLLoreKind> {
        authenticated_user(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        blocking(app_state(ctx)?, move |conn| {
            create_lore_kind_sync(conn, &viewer, world_id, &name, fields)
        })
        .await
    }

    /// Rename a world's own kind or change its fields. A field taken away
    /// keeps its values on entries until they are cleared.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn update_lore_kind(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        name: Option<String>,
        fields: Option<Vec<GraphQLLoreKindField>>,
    ) -> GraphQLResult<GraphQLLoreKind> {
        authenticated_user(ctx)?;
        let world_id = blocking(app_state(ctx)?, move |conn| custom_kind_world(conn, id)).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        blocking(app_state(ctx)?, move |conn| {
            update_lore_kind_sync(conn, &viewer, id, name, fields)
        })
        .await
    }

    /// Delete a world's own kind. Its entries keep their values.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_lore_kind(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        authenticated_user(ctx)?;
        let world_id = blocking(app_state(ctx)?, move |conn| custom_kind_world(conn, id)).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        blocking(app_state(ctx)?, move |conn| {
            delete_lore_kind_sync(conn, &viewer, id)
        })
        .await
    }

    /// Give an entry a kind and fill in its facts. Values not named are
    /// kept; an empty value clears one.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn set_lore_entry_kind(
        &self,
        ctx: &Context<'_>,
        input: SetLoreEntryKindInput,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let user = authenticated_user(ctx)?;
        let state = app_state(ctx)?;
        require_lore_permission(
            state,
            user.user_id,
            user.is_admin,
            input.lore_entry_id,
            ActorPermissionLevel::Editor,
        )
        .await?;
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, input.lore_entry_id)
                .await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        blocking(state, move |conn| {
            set_lore_entry_kind_sync(conn, &viewer, input)
        })
        .await
        .map(GraphQLLoreEntry::from)
    }
}

#[cfg(test)]
#[path = "lore_kinds_tests.rs"]
mod tests;
