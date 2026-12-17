//! Spec 108 US3: the facts at a glance. A world's lore kinds (built in and
//! its own), an entry's kind and field values, and the infobox a reader
//! sees: values rendered with their links, Game-Master-only fields left out
//! for everyone else.

use async_graphql::{
    Context, Error, ErrorExtensions, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::Utc;
use sqlx::pool::PoolConnection;
use sqlx::{Connection as _, PgConnection, Postgres};
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::lore_kinds::{
    Kind, KindField, MAX_VALUE_CHARS, kind_in_world_pg, kinds_of_world_pg, tidy_fields,
};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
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

async fn connection(state: &AppState) -> GraphQLResult<PoolConnection<Postgres>> {
    crate::db::acquire(&state.pg).await.map_err(database)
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

async fn name_taken(
    conn: &mut PgConnection,
    world_id: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> GraphQLResult<()> {
    let lowered = name.to_lowercase();
    let clash = sqlx::query!(
        "SELECT id, name FROM world_lore_kinds WHERE world_id = $1",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?
    .into_iter()
    .any(|row| Some(row.id) != except && row.name.to_lowercase() == lowered);
    if clash {
        return Err(Error::new(format!(
            "This world already has a kind called \"{name}\""
        )));
    }
    Ok(())
}

/// One lore entry, whole.
async fn load_entry(conn: &mut PgConnection, id: Uuid) -> Result<Option<LoreEntry>, sqlx::Error> {
    sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// Testable core of `worldLoreKinds`.
pub async fn world_lore_kinds_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreKind>> {
    let runs = viewer.runs_world_pg(conn, world_id).await;
    Ok(kinds_of_world_pg(conn, world_id)
        .await
        .map_err(database)?
        .into_iter()
        .map(|k| GraphQLLoreKind::seen(k, runs))
        .collect())
}

/// Testable core of `createLoreKind`.
pub async fn create_lore_kind_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    name: &str,
    fields: Vec<GraphQLLoreKindField>,
) -> GraphQLResult<GraphQLLoreKind> {
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    let name = tidy_name(name)?;
    name_taken(conn, world_id, &name, None).await?;
    let fields =
        tidy_fields(fields.into_iter().map(KindField::from).collect()).map_err(Error::new)?;
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_kinds (id, world_id, name, fields, created_by)
         VALUES ($1, $2, $3, $4, $5)",
        id,
        world_id,
        name,
        serde_json::to_value(&fields).map_err(database)?,
        viewer.user_id,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok(GraphQLLoreKind::seen(
        crate::lore_kinds::from_row(id, name, serde_json::to_value(&fields).map_err(database)?),
        true,
    ))
}

async fn custom_kind_world(conn: &mut PgConnection, id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!("SELECT world_id FROM world_lore_kinds WHERE id = $1", id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database)?
        .ok_or_else(|| Error::new("No such kind; the built-in kinds cannot be changed"))
}

/// Testable core of `updateLoreKind`. Values of a field taken away are
/// kept on their entries until cleared (FR-025).
pub async fn update_lore_kind_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
    name: Option<String>,
    fields: Option<Vec<GraphQLLoreKindField>>,
) -> GraphQLResult<GraphQLLoreKind> {
    let world_id = custom_kind_world(conn, id).await?;
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    if let Some(name) = name {
        let name = tidy_name(&name)?;
        name_taken(conn, world_id, &name, Some(id)).await?;
        sqlx::query!(
            "UPDATE world_lore_kinds SET name = $2 WHERE id = $1",
            id,
            name
        )
        .execute(&mut *conn)
        .await
        .map_err(database)?;
    }
    if let Some(fields) = fields {
        let fields =
            tidy_fields(fields.into_iter().map(KindField::from).collect()).map_err(Error::new)?;
        sqlx::query!(
            "UPDATE world_lore_kinds SET fields = $2 WHERE id = $1",
            id,
            serde_json::to_value(&fields).map_err(database)?
        )
        .execute(&mut *conn)
        .await
        .map_err(database)?;
    }
    sqlx::query!(
        "UPDATE world_lore_kinds SET updated_at = $2 WHERE id = $1",
        id,
        Utc::now()
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    let kind = kind_in_world_pg(conn, world_id, &id.to_string())
        .await
        .map_err(database)?
        .ok_or_else(|| Error::new("No such kind"))?;
    // Which fields are the Game Master's may have changed: links in them
    // are counted again.
    reindex_entries_of_kind(conn, world_id, &kind.key).await?;
    Ok(GraphQLLoreKind::seen(kind, true))
}

/// Testable core of `deleteLoreKind`. Its entries keep their values and
/// lose only the kind.
pub async fn delete_lore_kind_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
) -> GraphQLResult<bool> {
    let world_id = custom_kind_world(conn, id).await?;
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    let key = id.to_string();
    {
        let mut tx = conn.begin().await.map_err(database)?;
        sqlx::query!(
            "UPDATE world_lore_entries SET kind = NULL WHERE world_id = $1 AND kind = $2",
            world_id,
            key
        )
        .execute(&mut *tx)
        .await
        .map_err(database)?;
        sqlx::query!("DELETE FROM world_lore_kinds WHERE id = $1", id)
            .execute(&mut *tx)
            .await
            .map_err(database)?;
        tx.commit().await.map_err(database)?;
    }
    // With no kind, every value counts as the Game Master's.
    let entries = sqlx::query!(
        "SELECT id, content FROM world_lore_entries
         WHERE world_id = $1 AND field_values <> '{}'::jsonb AND kind IS NULL",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    for entry in entries {
        crate::markdown::links::reindex_lore_entry_pg(
            conn,
            world_id,
            entry.id,
            &entry.content,
            &crate::markdown::links::LinkReader::game_master(),
        )
        .await
        .map_err(database)?;
    }
    Ok(true)
}

async fn reindex_entries_of_kind(
    conn: &mut PgConnection,
    world_id: Uuid,
    key: &str,
) -> GraphQLResult<()> {
    let entries = sqlx::query!(
        "SELECT id, content FROM world_lore_entries WHERE world_id = $1 AND kind = $2",
        world_id,
        key
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    for entry in entries {
        crate::markdown::links::reindex_lore_entry_pg(
            conn,
            world_id,
            entry.id,
            &entry.content,
            &crate::markdown::links::LinkReader::game_master(),
        )
        .await
        .map_err(database)?;
    }
    Ok(())
}

/// Testable core of `setLoreEntryKind`, for an editor of the entry. A
/// writer who does not run the world can neither see nor change a
/// Game-Master-only value; theirs are merged around it.
pub async fn set_lore_entry_kind_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    input: SetLoreEntryKindInput,
) -> GraphQLResult<LoreEntry> {
    let entry = load_entry(conn, input.lore_entry_id)
        .await
        .map_err(database)?
        .ok_or_else(|| Error::new("lore entry not found"))?;
    refuse_if_paused_pg(conn, entry.world_id)
        .await
        .map_err(Error::from)?;
    let runs = viewer.runs_world_pg(conn, entry.world_id).await;
    let kind = match &input.kind {
        Some(key) => Some(
            kind_in_world_pg(conn, entry.world_id, key)
                .await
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
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = $2, field_values = $3, updated_at = $4
         WHERE id = $1",
        entry.id,
        input.kind.as_deref(),
        serde_json::Value::Object(values),
        Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    let writer = crate::markdown::links::LinkReader::for_viewer_pg(conn, *viewer, entry.world_id)
        .await
        .map_err(database)?;
    crate::markdown::links::reindex_lore_entry_pg(
        conn,
        entry.world_id,
        entry.id,
        &entry.content,
        &writer,
    )
    .await
    .map_err(database)?;
    load_entry(conn, entry.id)
        .await
        .map_err(database)?
        .ok_or_else(|| database(sqlx::Error::RowNotFound))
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
    let mut conn = connection(state).await?;
    let runs = viewer.runs_world_pg(&mut conn, world_id).await;
    let kind = match &kind_key {
        Some(key) => kind_in_world_pg(&mut conn, world_id, key)
            .await
            .map_err(database)?,
        None => None,
    };
    let rows = crate::lore_kinds::values_with_sight(kind.as_ref(), &values);
    drop(conn);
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
        let mut conn = connection(app_state(ctx)?).await?;
        world_lore_kinds_pg(&mut conn, &viewer, world_id).await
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
        let mut conn = connection(app_state(ctx)?).await?;
        create_lore_kind_pg(&mut conn, &viewer, world_id, &name, fields).await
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
        let mut conn = connection(app_state(ctx)?).await?;
        let world_id = custom_kind_world(&mut conn, id).await?;
        let viewer = crate::auth::viewer::viewer_for_on(ctx, &mut conn, world_id).await?;
        update_lore_kind_pg(&mut conn, &viewer, id, name, fields).await
    }

    /// Delete a world's own kind. Its entries keep their values.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_lore_kind(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        authenticated_user(ctx)?;
        let mut conn = connection(app_state(ctx)?).await?;
        let world_id = custom_kind_world(&mut conn, id).await?;
        let viewer = crate::auth::viewer::viewer_for_on(ctx, &mut conn, world_id).await?;
        delete_lore_kind_pg(&mut conn, &viewer, id).await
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
        let mut conn = connection(state).await?;
        let entry = set_lore_entry_kind_pg(&mut conn, &viewer, input).await?;
        crate::lore_events::announce_entry_pg(&mut conn, entry.id, user.user_id).await;
        Ok(GraphQLLoreEntry::from(entry))
    }
}

#[cfg(test)]
#[path = "lore_kinds_tests.rs"]
mod tests;
