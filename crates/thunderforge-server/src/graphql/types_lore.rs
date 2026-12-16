//! The world lore wiki: entries, their revisions, images and permissions
//! (spec 012).

use super::ActorPermissionLevel;
use async_graphql::SimpleObject;
use chrono::NaiveDateTime;

use crate::models::{LoreEntry, LoreImageAsset, LorePermission, LoreRevision};

/// A world-scoped wiki page (FR-001..FR-021). `myPermissionLevel` and
/// `renderedHtml` are per-request-computed complex fields: `content` is
/// re-rendered (GFM parse + link resolution + sanitize) on every read
/// rather than cached, keeping `renderedHtml` always consistent with the
/// current `content`/live `world_lore_links` state (research.md 1, 2).
#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct GraphQLLoreEntry {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub title: String,
    pub slug: String,
    /// The stored Markdown, every secret included. Readers get `content`,
    /// which leaves out the secrets they may not see (spec 108, FR-028).
    #[graphql(skip)]
    pub content: String,
    pub current_revision_id: Option<uuid::Uuid>,
    pub created_by: uuid::Uuid,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
    /// Spec 031 (FR-038): the entry this one sits under, `null` for a root.
    /// A plain column rather than a nested `parent` object — the client
    /// already loads the world's entries to draw the tree, and an object
    /// here would be the same rows fetched twice.
    pub parent_id: Option<uuid::Uuid>,
    /// Spec 105 (R4): hidden from players unless the Game Master has shown
    /// it to them. Only those who may see a hidden entry ever receive one.
    pub hidden: bool,
    /// Spec 015: true when this entry is currently disabled in response to
    /// a DMCA takedown notice — `title`/`content` are a placeholder, not
    /// the real content (contracts/graphql-moderation.md).
    pub moderated: bool,
    /// The disabling case's id, present only on a moderation placeholder.
    pub moderation_case_id: Option<uuid::Uuid>,
    /// Spec 108 (US1): the opening paragraph's first letter set large.
    pub drop_cap: bool,
    #[graphql(skip)]
    pub imagery: crate::graphql::lore_imagery::Imagery,
    /// Spec 108 (US3): a built-in kind's key or a custom kind's id.
    pub kind: Option<String>,
    /// Spec 108 (US3): read through `infobox`, which leaves out what the
    /// reader may not see.
    #[graphql(skip)]
    pub field_values: serde_json::Value,
    /// Spec 108 (US5): when it happened on the world's calendar.
    pub date_start: Option<crate::graphql::lore_time_place::LoreDate>,
    /// Spec 108 (US5): the end of a range; null for a single date.
    pub date_end: Option<crate::graphql::lore_time_place::LoreDate>,
}

#[async_graphql::ComplexObject]
impl GraphQLLoreEntry {
    /// Written through an AI assistant connection, if it was (spec 107).
    async fn ai_assisted(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::mcp::ai_tag::AiAssistedTag>> {
        crate::mcp::ai_tag::ai_assisted(ctx, crate::mcp::provenance::Kind::LoreEntry, self.id).await
    }

    /// Effective Viewer/Editor/Owner level the calling user holds on this
    /// entry: DM of the entry's world always resolves to Owner;
    /// otherwise the caller's explicit `world_lore_permissions` row, else
    /// Viewer (FR-003).
    async fn my_permission_level(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<ActorPermissionLevel> {
        let state = crate::graphql::app_state(ctx)?;
        let auth_user = crate::graphql::authenticated_user(ctx)?;
        crate::auth::lore_permissions::effective_lore_permission(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            self.id,
        )
        .await
    }

    /// Spec 105 (FR-019): to whom the Game Master has shown this entry.
    /// Empty for anyone who does not run the world.
    async fn shown_to(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Vec<crate::graphql::reveals::GraphQLReveal>> {
        crate::graphql::reveals::shown_to(
            ctx,
            self.world_id,
            crate::auth::reveals::RevealTarget::LoreEntry,
            self.id,
        )
        .await
    }

    /// The entry's Markdown as the caller may see it: without the secrets
    /// they may not see (spec 108, FR-028).
    #[graphql(name = "content")]
    async fn reader_content(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<String> {
        crate::graphql::lore_reader::content_for_caller(ctx, self.world_id, self.id, &self.content)
            .await
    }

    /// Server-rendered, sanitized GFM HTML for `content`, with resolved
    /// in-text links substituted in as real anchors/broken-link spans
    /// (FR-004, FR-005, FR-007).
    async fn rendered_html(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<String> {
        let may_edit = self.may_edit(ctx).await?;
        let content = crate::graphql::lore_reader::content_for_caller(
            ctx,
            self.world_id,
            self.id,
            &self.content,
        )
        .await?;
        crate::graphql::queries::lore::render_lore_content(
            ctx,
            self.world_id,
            &content,
            crate::graphql::queries::lore::LinksFrom::Stored(
                crate::markdown::links::LinkSource::LoreEntry(self.id),
            ),
            may_edit,
        )
        .await
    }

    /// Every lore entry whose body currently contains a resolved in-text
    /// link to this entry (FR-006).
    async fn linked_from(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Vec<GraphQLLoreEntry>> {
        let state = crate::graphql::app_state(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, self.world_id).await?;
        crate::graphql::queries::lore::lore_entries_linking_to(
            state,
            viewer,
            self.world_id,
            self.id,
        )
        .await
    }

    /// Spec 105 (FR-022): every text linking here that the reader may see,
    /// of any kind.
    async fn backlinks(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Vec<crate::graphql::backlinks::GraphQLBacklink>> {
        crate::graphql::backlinks::backlinks(
            ctx,
            self.world_id,
            crate::markdown::links::LinkTarget::LoreEntry(self.id),
        )
        .await
    }

    /// Spec 108 (US1): the cover across the top of the entry. Served at
    /// the entry's own image route, so whoever may not see the entry gets
    /// nothing (FR-008).
    async fn cover(&self) -> Option<crate::graphql::lore_imagery::LoreImage> {
        self.imagery.cover()
    }

    /// Spec 108 (US1): the image the opening paragraph wraps around.
    async fn lead(&self) -> Option<crate::graphql::lore_imagery::LoreLeadImage> {
        self.imagery.lead()
    }

    /// Spec 108 (US3): the entry's facts at a glance, as this reader may
    /// see them. Null without a kind or values.
    async fn infobox(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::graphql::lore_kinds::LoreInfobox>> {
        if self.moderated {
            return Ok(None);
        }
        crate::graphql::lore_kinds::infobox_for_caller(ctx, self).await
    }

    /// Spec 108 (US5): the latest session recap that linked this entry.
    async fn last_came_up_in(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::graphql::lore_recaps::SessionRecapRef>> {
        if self.moderated {
            return Ok(None);
        }
        crate::graphql::lore_recaps::last_came_up_in(ctx, self.id).await
    }

    /// Spec 108 (US5): where the entry sits on the world's map.
    async fn map_pin(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::graphql::lore_time_place::LoreMapPin>> {
        if self.moderated {
            return Ok(None);
        }
        crate::graphql::lore_time_place::pin_of(ctx, self.id).await
    }

    /// Spec 108 (FR-015): the other names links may use for this entry.
    async fn aliases(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Vec<crate::graphql::lore_wiki::GraphQLLoreAlias>> {
        if self.moderated {
            return Ok(Vec::new());
        }
        let state = crate::graphql::app_state(ctx)?;
        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
        let entry_id = self.id;
        tokio::task::spawn_blocking(move || {
            crate::graphql::lore_wiki::aliases_of(&mut conn, entry_id)
        })
        .await
        .map_err(|_| async_graphql::Error::new("Failed to spawn blocking task"))?
        .map_err(|_| async_graphql::Error::new("Failed to load aliases"))
    }

    /// Spec 031 (FR-038): this entry's tags, normalised and alphabetical.
    ///
    /// A resolver rather than a column, for the same reason `price` is one on
    /// an item: tags live in their own table, and a moderation placeholder
    /// must not carry any — a blanked entry still labelled "ancient ruins"
    /// would be the one piece of real content left on it.
    async fn tags(&self, ctx: &async_graphql::Context<'_>) -> async_graphql::Result<Vec<String>> {
        if self.moderated {
            return Ok(Vec::new());
        }
        let state = crate::graphql::app_state(ctx)?;
        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
        let entry_id = self.id;
        tokio::task::spawn_blocking(move || {
            crate::graphql::mutations_lore_tree::tags_for_entry(&mut conn, entry_id)
        })
        .await
        .map_err(|_| async_graphql::Error::new("Failed to spawn blocking task"))?
        .map_err(|_| async_graphql::Error::new("Failed to load lore tags"))
    }
}

impl GraphQLLoreEntry {
    /// Whether the caller may edit this entry, so a dead link is marked for
    /// them (FR-025). Never while a Game Master sees the world as a player.
    async fn may_edit(&self, ctx: &async_graphql::Context<'_>) -> async_graphql::Result<bool> {
        let viewer = crate::auth::viewer::viewer_for(ctx, self.world_id).await?;
        if viewer.viewing_as {
            return Ok(false);
        }
        let state = crate::graphql::app_state(ctx)?;
        let level = crate::auth::lore_permissions::effective_lore_permission(
            state,
            viewer.user_id,
            viewer.is_admin,
            self.id,
        )
        .await?;
        Ok(level != ActorPermissionLevel::Viewer)
    }
}

impl From<LoreEntry> for GraphQLLoreEntry {
    fn from(row: LoreEntry) -> Self {
        Self {
            id: row.id,
            world_id: row.world_id,
            title: row.title,
            slug: row.slug,
            content: row.content,
            current_revision_id: row.current_revision_id,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
            parent_id: row.parent_id,
            hidden: row.hidden,
            moderated: false,
            moderation_case_id: None,
            drop_cap: row.drop_cap,
            imagery: crate::graphql::lore_imagery::Imagery {
                cover_asset_id: row.cover_asset_id,
                cover_focal_x: row.cover_focal_x,
                cover_focal_y: row.cover_focal_y,
                lead_asset_id: row.lead_asset_id,
                lead_caption: row.lead_caption,
            },
            kind: row.kind,
            field_values: row.field_values,
            date_start: crate::graphql::lore_time_place::LoreDate::from_parts(
                row.date_start_year,
                row.date_start_month,
                row.date_start_day,
            ),
            date_end: crate::graphql::lore_time_place::LoreDate::from_parts(
                row.date_end_year,
                row.date_end_month,
                row.date_end_day,
            ),
        }
    }
}

/// An immutable snapshot of a lore entry's Markdown content at one point
/// in save time (FR-016/017/018).
#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct GraphQLLoreRevision {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    /// The revision's stored Markdown; readers get `contentMarkdown`,
    /// without the secrets they may not see (spec 108, FR-028).
    #[graphql(skip)]
    pub content_markdown: String,
    pub author_id: uuid::Uuid,
    pub restored_from_revision_id: Option<uuid::Uuid>,
    pub created_at: NaiveDateTime,
}

#[async_graphql::ComplexObject]
impl GraphQLLoreRevision {
    /// Made by an assistant's write (spec 107).
    async fn via_assistant(&self, ctx: &async_graphql::Context<'_>) -> async_graphql::Result<bool> {
        use crate::schema::world_lore_revisions;
        use diesel::prelude::*;
        let state = ctx.data::<crate::state::AppState>()?;
        let mut conn = state.db_pool.get()?;
        let id = self.id;
        let via: Option<i64> = tokio::task::spawn_blocking(move || {
            world_lore_revisions::table
                .find(id)
                .select(world_lore_revisions::via_assistant_write_id)
                .first::<Option<i64>>(&mut conn)
                .optional()
                .map(Option::flatten)
        })
        .await
        .map_err(|_| async_graphql::Error::new("Failed to spawn blocking task"))??;
        Ok(via.is_some())
    }

    /// The revision's Markdown as the caller may see it (spec 108).
    #[graphql(name = "contentMarkdown")]
    async fn reader_content_markdown(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<String> {
        if !self.content_markdown.contains(":::secret") {
            return Ok(self.content_markdown.clone());
        }
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, self.lore_entry_id).await?;
        crate::graphql::lore_reader::content_for_caller(
            ctx,
            world_id,
            self.lore_entry_id,
            &self.content_markdown,
        )
        .await
    }

    /// Re-rendered on read for this specific historical revision
    /// (contracts/lore-revisions.md) - resolves in-text links against
    /// the world's current entries/actors (a past revision's links are
    /// not themselves versioned; only its Markdown text is).
    async fn rendered_html(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<String> {
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, self.lore_entry_id).await?;
        let content = crate::graphql::lore_reader::content_for_caller(
            ctx,
            world_id,
            self.lore_entry_id,
            &self.content_markdown,
        )
        .await?;
        // A past revision's links are not stored; its entry's are the
        // nearest the writer's view is known.
        crate::graphql::queries::lore::render_lore_content(
            ctx,
            world_id,
            &content,
            crate::graphql::queries::lore::LinksFrom::Stored(
                crate::markdown::links::LinkSource::LoreEntry(self.lore_entry_id),
            ),
            false,
        )
        .await
    }
}

impl From<LoreRevision> for GraphQLLoreRevision {
    fn from(row: LoreRevision) -> Self {
        Self {
            id: row.id,
            lore_entry_id: row.lore_entry_id,
            content_markdown: row.content_markdown,
            author_id: row.author_id,
            restored_from_revision_id: row.restored_from_revision_id,
            created_at: row.created_at,
        }
    }
}

/// A lore entry's ownership-block entry: one explicit (lore entry,
/// world member, permission level) grant. Direct structural mirror of
/// `GraphQLActorPermission` (spec 010), generalized to lore entries.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLLorePermission {
    pub lore_entry_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub level: ActorPermissionLevel,
    pub updated_at: NaiveDateTime,
}

impl From<LorePermission> for GraphQLLorePermission {
    fn from(row: LorePermission) -> Self {
        Self {
            lore_entry_id: row.lore_entry_id,
            user_id: row.world_member_user_id,
            level: ActorPermissionLevel::from_db_str(&row.level)
                .unwrap_or(ActorPermissionLevel::Viewer),
            updated_at: row.updated_at,
        }
    }
}

/// An uploaded/pasted image attached to a lore entry (FR-008/009).
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLLoreImageAsset {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    pub url: String,
    pub thumbnail_url: String,
    pub byte_size: i32,
    pub created_at: NaiveDateTime,
}

impl From<LoreImageAsset> for GraphQLLoreImageAsset {
    fn from(row: LoreImageAsset) -> Self {
        Self {
            id: row.id,
            lore_entry_id: row.lore_entry_id,
            url: format!("/lore-assets/{}", row.id),
            thumbnail_url: format!("/lore-assets/{}/thumb", row.id),
            byte_size: row.byte_size as i32,
            created_at: row.created_at,
        }
    }
}

// ============================================================================
