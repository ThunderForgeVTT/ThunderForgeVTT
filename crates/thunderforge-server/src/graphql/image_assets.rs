//! Spec 111: an assistant manages a world's images.
//!
//! Spec 110's upload ticket, asked for per target: an actor's portrait or
//! token art, the world's own images, and a scene's art (lore keeps
//! `requestLoreImageUpload`). Each request refuses exactly as the target's
//! own upload mutation does, through the same `authorize_*` function, and
//! the ticket's route runs that upload again when the bytes arrive (see
//! `image_upload_tickets`).
//!
//! Beside them, what managing those images takes: a read per target, a
//! scene's background set from one of its images, and the removals the app
//! lacked as tools (`removeLoreImage`, `clearSceneBackground`; the actor's
//! and the world's own `remove*` are tagged where they live).
//!
//! Every function here takes its connections one at a time and never holds
//! one while another is taken (spec 109's nested-checkout rule): the
//! `authorize_*` helpers take and drop their own before the ticket is
//! written on a fresh one.

use async_graphql::{Context, Enum, Error, ErrorExtensions, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, NaiveDateTime, Utc};
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::db_types::CanvasImageAssetKindEnum;
use crate::graphql::helpers::{load_visible_world_by_id, require_visible_world};
use crate::graphql::mutations_actor_images::{actor_images_impl, authorize_actor_image_upload};
use crate::graphql::mutations_assets::{
    GraphQLCanvasImageAssetKind, authorize_canvas_image_upload,
};
use crate::graphql::mutations_lore_images::authorize_lore_image_upload;
use crate::graphql::mutations_world_images::{
    GraphQLWorldImages, WorldImageRole, authorize_world_image_upload, world_images_of,
};
use crate::graphql::types::{ActorPermissionLevel, GraphQLActorImage, GraphQLLoreImageAsset};
use crate::graphql::{app_state, authenticated_user};
use crate::image_generation::admission::Requester;
use crate::image_generation::graphql::requester;
use crate::image_upload_tickets::{Target, issue, upload_url};
use crate::mcp::directive::mcp;
use crate::models::LoreImageAsset;
use crate::picture_references::depicted::{self, DepictedAs};
use crate::picture_references::{graphql::authorize_upload, graphql_views};
use crate::scene_levels::{LevelChanges, update_level};
use crate::state::AppState;

/// What an upload ticket puts its image on.
#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum ImageUploadTarget {
    LoreEntry,
    Actor,
    World,
    Scene,
    /// Spec 129: a character's reference sheet.
    ActorSheet,
    /// Spec 129: one of a location's views.
    PlaceView,
}

/// Spec 111: a one-time URL to upload one image to one target.
#[derive(SimpleObject, Debug, Clone)]
pub struct ImageUploadTicket {
    /// The ticket's own id (not its secret).
    pub id: Uuid,
    pub target: ImageUploadTarget,
    /// The lore entry, actor, world or scene the image goes on.
    pub target_id: Uuid,
    /// The actor's or world's role the image fills, or the scene image's
    /// kind (`background` or `pasted`).
    pub role: Option<String>,
    /// `PUT` the image's raw bytes here, with its `Content-Type`. The URL is
    /// the whole credential: send no other.
    pub url: String,
    pub expires_at: DateTime<Utc>,
    /// `ACTOR_SHEET` only: set when the short description plainly says
    /// otherwise than `depictedAs`. Pass it on.
    pub notice: Option<String>,
}

/// One image uploaded to a scene.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct SceneImage {
    pub id: Uuid,
    pub scene_id: Uuid,
    pub world_id: Uuid,
    pub kind: GraphQLCanvasImageAssetKind,
    pub url: String,
    pub width: i32,
    pub height: i32,
    pub byte_size: i64,
    pub created_at: NaiveDateTime,
    /// Whether it is the scene's background now.
    pub background: bool,
}

fn not_found(what: &str) -> Error {
    Error::new(format!("{what} not found")).extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

fn db_error(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

/// The caller's assistant connection and public origin, when an assistant
/// is calling.
fn caller_context(ctx: &Context<'_>) -> (Option<Uuid>, Option<String>) {
    let connection_id = ctx
        .data_opt::<crate::mcp::grant::McpCall>()
        .map(|call| call.connection_id);
    let origin = ctx
        .data_opt::<crate::graphql::assistants::PublicOrigin>()
        .map(|o| o.0.clone());
    (connection_id, origin)
}

/// Who asks for a ticket, and from where.
#[derive(Debug, Clone, Copy)]
pub struct Asker<'a> {
    pub user_id: Uuid,
    pub is_admin: bool,
    pub connection_id: Option<Uuid>,
    pub origin: Option<&'a str>,
}

/// Issues a ticket for `target`, already authorised. Holds one connection.
async fn issue_ticket(
    state: &AppState,
    asker: Asker<'_>,
    target: Target,
    kind: ImageUploadTarget,
) -> GraphQLResult<ImageUploadTicket> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
    let issued = issue(
        &mut conn,
        asker.user_id,
        &target,
        asker.is_admin,
        asker.connection_id,
        Utc::now(),
    )
    .await
    .map_err(db_error)?;
    Ok(ImageUploadTicket {
        id: issued.id,
        target: kind,
        target_id: target.id(),
        role: target.role(),
        url: upload_url(asker.origin, &issued.token),
        expires_at: issued.expires_at,
        notice: None,
    })
}

/// Refuses exactly as `uploadActorImage` would, then issues the ticket.
pub async fn request_actor_image_upload_impl(
    state: &AppState,
    asker: Asker<'_>,
    actor_id: Uuid,
    role: String,
) -> GraphQLResult<ImageUploadTicket> {
    authorize_actor_image_upload(state, asker.user_id, asker.is_admin, actor_id, &role)
        .await
        .map_err(crate::graphql::mutations_actor_images::to_graphql_error)?;
    issue_ticket(
        state,
        asker,
        Target::Actor { actor_id, role },
        ImageUploadTarget::Actor,
    )
    .await
}

/// Refuses whoever may not set the character's art, then issues the ticket.
pub async fn request_actor_sheet_upload_impl(
    state: &AppState,
    who: &Requester,
    origin: Option<&str>,
    actor_id: Uuid,
    subject: &str,
    answer: &depicted::Asked,
) -> GraphQLResult<ImageUploadTicket> {
    let subject = authorize_upload(state, who, actor_id, subject).await?;
    let depicted = Some(answer.required()?);
    let notice = depicted::notice(&subject, depicted.as_ref()).map(str::to_owned);
    let asker = Asker {
        user_id: who.user_id,
        is_admin: who.is_admin,
        connection_id: who.connection_id,
        origin,
    };
    let target = Target::ActorSheet {
        actor_id,
        subject,
        depicted,
    };
    let ticket = issue_ticket(state, asker, target, ImageUploadTarget::ActorSheet).await?;
    Ok(ImageUploadTicket { notice, ..ticket })
}

/// Refuses whoever may not edit the view's location, then issues the ticket.
pub async fn request_place_view_upload_impl(
    state: &AppState,
    who: &Requester,
    origin: Option<&str>,
    view_id: Uuid,
) -> GraphQLResult<ImageUploadTicket> {
    graphql_views::authorize_upload(state, who, view_id).await?;
    let asker = Asker {
        user_id: who.user_id,
        is_admin: who.is_admin,
        connection_id: who.connection_id,
        origin,
    };
    issue_ticket(
        state,
        asker,
        Target::PlaceView { view_id },
        ImageUploadTarget::PlaceView,
    )
    .await
}

/// Refuses exactly as `uploadWorldImage` would, then issues the ticket.
pub async fn request_world_image_upload_impl(
    state: &AppState,
    asker: Asker<'_>,
    world_id: Uuid,
    role: WorldImageRole,
) -> GraphQLResult<ImageUploadTicket> {
    authorize_world_image_upload(state, asker.user_id, asker.is_admin, world_id)
        .await
        .map_err(crate::graphql::mutations_world_images::world_image_error)?;
    issue_ticket(
        state,
        asker,
        Target::World { world_id, role },
        ImageUploadTarget::World,
    )
    .await
}

/// The world a scene belongs to.
async fn world_of_scene(state: &AppState, scene_id: Uuid) -> GraphQLResult<Uuid> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
    sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", scene_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Scene"))
}

/// Refuses exactly as `uploadCanvasImage` would for the scene's own world,
/// then issues the ticket.
pub async fn request_scene_image_upload_impl(
    state: &AppState,
    asker: Asker<'_>,
    scene_id: Uuid,
    kind: GraphQLCanvasImageAssetKind,
) -> GraphQLResult<ImageUploadTicket> {
    let world_id = world_of_scene(state, scene_id).await?;
    authorize_canvas_image_upload(state, asker.user_id, world_id)
        .await
        .map_err(crate::graphql::mutations_assets::to_graphql_error)?;
    issue_ticket(
        state,
        asker,
        Target::Scene { scene_id, kind },
        ImageUploadTarget::Scene,
    )
    .await
}

/// Every image uploaded to a lore entry the viewer may read, newest first.
pub async fn lore_entry_images_impl(
    state: &AppState,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Vec<LoreImageAsset>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);
    let world_id = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
        sqlx::query_scalar!(
            "SELECT world_id FROM world_lore_entries WHERE id = $1",
            lore_entry_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?
        .ok_or_else(crate::auth::lore_visibility::lore_not_found)?
    };
    require_visible_world(state, user_id, is_admin, world_id).await?;
    crate::auth::lore_visibility::require_lore_visible(state, viewer, lore_entry_id).await?;
    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Viewer,
    )
    .await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
    sqlx::query_as!(
        LoreImageAsset,
        "SELECT id, lore_entry_id, uploaded_by, original_filename, content_type, byte_size,
                created_at
         FROM world_lore_image_assets WHERE lore_entry_id = $1
         ORDER BY created_at DESC, id DESC",
        lore_entry_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)
}

/// An actor's images, for whoever may read the actor.
pub async fn actor_images_for(
    state: &AppState,
    viewer: Viewer,
    actor_id: Uuid,
) -> GraphQLResult<Vec<GraphQLActorImage>> {
    require_actor_permission(
        state,
        viewer.user_id,
        viewer.is_admin,
        actor_id,
        ActorPermissionLevel::Viewer,
    )
    .await?;
    crate::auth::npc_visibility::require_actor_visible(state, viewer, actor_id).await?;
    Ok(actor_images_impl(state, actor_id)
        .await?
        .into_iter()
        .map(GraphQLActorImage::from)
        .collect())
}

/// A world's own images, for any member who may see the world.
pub async fn world_images_for(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<GraphQLWorldImages> {
    if load_visible_world_by_id(state, user_id, is_admin, world_id)
        .await?
        .is_none()
    {
        return Err(not_found("World"));
    }
    world_images_of(state, world_id).await
}

/// One scene's images, each saying whether it is the background, for
/// whoever may see the scene.
pub async fn scene_images_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
) -> GraphQLResult<Vec<SceneImage>> {
    if crate::graphql::queries::scene::scene_impl(state, user_id, is_admin, scene_id)
        .await?
        .is_none()
    {
        return Err(not_found("Scene"));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
    let rows = sqlx::query!(
        r#"SELECT a.asset_id, a.world_id, a.kind AS "kind: CanvasImageAssetKindEnum",
                  a.width_px, a.height_px, a.byte_size, a.created_at,
                  (s.background_asset_id IS NOT DISTINCT FROM a.asset_id) AS "background!"
           FROM canvas_image_assets a
           JOIN scenes s ON s.scene_id = a.scene_id
           WHERE a.scene_id = $1
           ORDER BY a.created_at DESC, a.asset_id DESC"#,
        scene_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|r| SceneImage {
            id: r.asset_id,
            scene_id,
            world_id: r.world_id,
            kind: match r.kind {
                CanvasImageAssetKindEnum::Background => GraphQLCanvasImageAssetKind::Background,
                CanvasImageAssetKindEnum::Pasted => GraphQLCanvasImageAssetKind::Pasted,
            },
            url: format!("/api/canvas-assets/{}.webp", r.asset_id),
            width: r.width_px,
            height: r.height_px,
            byte_size: r.byte_size,
            created_at: r.created_at,
            background: r.background,
        })
        .collect())
}

/// Spec 107 FR-033 holds here: the scene on the table while the world is
/// being played is the table's, and its board is changed in the app.
pub(crate) async fn refuse_if_in_play(
    conn: &mut sqlx::PgConnection,
    scene_id: Uuid,
) -> GraphQLResult<()> {
    let row = sqlx::query!(
        r#"SELECT s.world_id, (w.active_scene_id IS NOT DISTINCT FROM s.scene_id) AS "active!"
           FROM scenes s JOIN worlds w ON w.id = s.world_id
           WHERE s.scene_id = $1"#,
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_error)?
    .ok_or_else(|| not_found("Scene"))?;
    if row.active
        && crate::play_pause::live_play::in_live_play(conn, row.world_id)
            .await
            .map_err(db_error)?
    {
        return Err(
            Error::new("This scene is in play: change its background in the app")
                .extend_with(|_, ext| ext.set("code", "SCENE_IN_PLAY")),
        );
    }
    Ok(())
}

/// The gate both background changes pass before anything else: the caller
/// runs the scene's world, it is not paused, and the scene is not in play.
/// Then the entry level, whose board is the scene's (spec 088).
async fn entry_level_for_change(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
) -> GraphQLResult<Uuid> {
    if !crate::auth::world_membership::is_dm_of_scene_pg(conn, user_id, is_admin, scene_id)
        .await
        .map_err(db_error)?
    {
        return Err(
            Error::new("Only the Game Master may change a scene's background")
                .extend_with(|_, ext| ext.set("code", "FORBIDDEN")),
        );
    }
    crate::play_pause::gate::refuse_scene_if_paused_pg(conn, scene_id).await?;
    refuse_if_in_play(conn, scene_id).await?;
    sqlx::query_scalar!(
        "SELECT level_id FROM scene_levels WHERE scene_id = $1 AND is_entry = true",
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_error)?
    .ok_or_else(|| not_found("Scene"))
}

/// Sets the scene's background to one of its world's scene images, as
/// `updateSceneLevel` does on the entry level. Answers with that image.
pub async fn set_scene_background_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    asset_id: Uuid,
    wall_edges: bool,
) -> GraphQLResult<SceneImage> {
    {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
        let level_id = entry_level_for_change(&mut conn, user_id, is_admin, scene_id).await?;
        update_level(
            &mut conn,
            user_id,
            is_admin,
            level_id,
            LevelChanges {
                background_asset_id: Some(asset_id),
                wall_edges,
                ..LevelChanges::default()
            },
        )
        .await
        .map_err(|e| crate::graphql::mutations_levels::said(e, "Failed to set the background"))?;
    }
    scene_images_impl(state, user_id, is_admin, scene_id)
        .await?
        .into_iter()
        .find(|image| image.id == asset_id)
        .ok_or_else(|| not_found("Scene image"))
}

/// Takes the scene's background off. `false` if it had none.
pub async fn clear_scene_background_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
    let level_id = entry_level_for_change(&mut conn, user_id, is_admin, scene_id).await?;
    let had = sqlx::query_scalar!(
        r#"SELECT (background_asset_id IS NOT NULL OR background_image_path IS NOT NULL) AS "had!"
           FROM scene_levels WHERE level_id = $1"#,
        level_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)?;
    if !had {
        return Ok(false);
    }
    update_level(
        &mut conn,
        user_id,
        is_admin,
        level_id,
        LevelChanges {
            clear_background: true,
            ..LevelChanges::default()
        },
    )
    .await
    .map_err(|e| crate::graphql::mutations_levels::said(e, "Failed to clear the background"))?;
    Ok(true)
}

/// Removes an image uploaded to a lore entry, for whoever may edit the
/// entry. Refused while the entry's text shows it; a cover or lead it was
/// is taken off with it. The stored bytes stay, as an actor's do.
pub async fn remove_lore_image_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_image_id: Uuid,
) -> GraphQLResult<bool> {
    let entry_id = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
        sqlx::query_scalar!(
            "SELECT lore_entry_id FROM world_lore_image_assets WHERE id = $1",
            lore_image_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?
    };
    let Some(entry_id) = entry_id else {
        return Err(not_found("Lore image"));
    };
    authorize_lore_image_upload(state, user_id, is_admin, entry_id)
        .await
        .map_err(crate::graphql::mutations_lore_images::to_graphql_error)?;

    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_error)?;
    let shown = sqlx::query_scalar!(
        r#"SELECT strpos(content, $2) > 0 AS "shown!" FROM world_lore_entries WHERE id = $1"#,
        entry_id,
        lore_image_id.to_string(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)?;
    if shown {
        return Err(Error::new(
            "The entry's text still shows this image: take it out of the text first",
        )
        .extend_with(|_, ext| ext.set("code", "IMAGE_IN_USE")));
    }
    let removed = sqlx::query!(
        "DELETE FROM world_lore_image_assets WHERE id = $1",
        lore_image_id
    )
    .execute(&mut *conn)
    .await
    .map_err(db_error)?
    .rows_affected();
    Ok(removed > 0)
}

#[derive(Default)]
pub struct ImageAssetQuery;

#[async_graphql::Object]
impl ImageAssetQuery {
    /// Every image uploaded to a lore entry, newest first. Any of them can be
    /// its cover or lead (`setLoreEntryImagery`); upload another with
    /// `requestLoreImageUpload`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry_images(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLLoreImageAsset>> {
        let state = app_state(ctx)?;
        let viewer = crate::auth::viewer::reader(ctx)?;
        Ok(lore_entry_images_impl(state, viewer, lore_entry_id)
            .await?
            .into_iter()
            .map(GraphQLLoreImageAsset::from)
            .collect())
    }

    /// An actor's images by role (`portrait`, `token`). Replace one with
    /// `requestActorImageUpload`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actor_images(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLActorImage>> {
        let state = app_state(ctx)?;
        actor_images_for(state, crate::auth::viewer::reader(ctx)?, actor_id).await
    }

    /// The world's icon, header, background and map; each is null until it
    /// is set. Set one with `requestWorldImageUpload`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_images(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<GraphQLWorldImages> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        world_images_for(state, user.user_id, user.is_admin, world_id).await
    }

    /// The images uploaded to a scene, newest first, each saying whether it
    /// is the scene's background. Make one the background with
    /// `setSceneBackground`; upload another with `requestSceneImageUpload`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn scene_images(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<Vec<SceneImage>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        scene_images_impl(state, user.user_id, user.is_admin, scene_id).await
    }
}

#[derive(Default)]
pub struct ImageAssetMutation;

#[async_graphql::Object]
impl ImageAssetMutation {
    /// Give a character or NPC a portrait or token picture from an image
    /// file, without sending its bytes through this conversation. Two
    /// steps:
    ///
    /// 1. Call this with the actor's id and `role`: `portrait` (the face on
    ///    its sheet) or `token` (what stands on the map). It answers with a
    ///    `url`, good for one upload within 10 minutes.
    /// 2. Upload the file's raw bytes to that URL with its content type,
    ///    for example `curl -X PUT --data-binary @portrait.webp -H
    ///    'Content-Type: image/webp' '<url>'`. The URL is the only
    ///    credential needed. The answer is JSON with the image (`id`,
    ///    `assetId`, `url`, `thumbnailUrl`); a refusal says why in
    ///    `message` (expired or used URL: ask for a new one).
    ///
    /// The upload is the set: it replaces any image the actor had in that
    /// role, and nothing else needs calling. See the actor's images with
    /// `actorImages`; take one off with `removeActorImage`. Images up to
    /// 25 MB, in any common format; they are stored as WebP.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn request_actor_image_upload(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        role: String,
    ) -> GraphQLResult<ImageUploadTicket> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (connection_id, origin) = caller_context(ctx);
        let asker = Asker {
            user_id: user.user_id,
            is_admin: user.is_admin,
            connection_id,
            origin: origin.as_deref(),
        };
        request_actor_image_upload_impl(state, asker, actor_id, role).await
    }

    /// Set a character's reference sheet, the picture that keeps the
    /// character looking the same in generated pictures, from an image
    /// file. Whoever may set the character's art may. Two steps:
    ///
    /// 1. Call this with the character's id, `subject`: what the
    ///    character is, in 1 to 120 characters ("a tall woman in dented
    ///    silver plate"), and `depictedAs`: whether that is a woman, a man
    ///    or something else (`depictedWords`: the person's own words for
    ///    it, up to 60 characters). Ask the person; never guess. It answers
    ///    with a `url`, good for one upload within 10 minutes.
    /// 2. Upload the file's raw bytes to that URL with its content type,
    ///    for example `curl -X PUT --data-binary @sheet.webp -H
    ///    'Content-Type: image/webp' '<url>'`. The URL is the only
    ///    credential needed. The answer is JSON with the picture (`version`,
    ///    `url`); a refusal says why in `message`.
    ///
    /// It replaces the sheet for later pictures; pictures already made do
    /// not change. See it with `actorReferenceSheet`. Images up to 25 MB.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn request_actor_sheet_upload(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        subject: String,
        depicted_as: Option<DepictedAs>,
        depicted_words: Option<String>,
    ) -> GraphQLResult<ImageUploadTicket> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        let (_, origin) = caller_context(ctx);
        let answer = depicted::Asked {
            depicted_as,
            words: depicted_words,
        };
        request_actor_sheet_upload_impl(state, &who, origin.as_deref(), actor_id, &subject, &answer)
            .await
    }

    /// Set the picture of one of a location's views from an image file.
    /// Whoever may edit the location's entry may. Two steps:
    ///
    /// 1. Call this with the view's id (from `placeViews`, or
    ///    `addPlaceView` for a new one). It answers with a `url`, good for
    ///    one upload within 10 minutes.
    /// 2. Upload the file's raw bytes to that URL with its content type,
    ///    for example `curl -X PUT --data-binary @gate.webp -H
    ///    'Content-Type: image/webp' '<url>'`. The URL is the only
    ///    credential needed. The answer is JSON with the picture (`version`,
    ///    `url`); a refusal says why in `message`.
    ///
    /// It replaces the view's picture for later pictures; pictures already
    /// made do not change. Images up to 25 MB.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn request_place_view_upload(
        &self,
        ctx: &Context<'_>,
        view_id: Uuid,
    ) -> GraphQLResult<ImageUploadTicket> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        let (_, origin) = caller_context(ctx);
        request_place_view_upload_impl(state, &who, origin.as_deref(), view_id).await
    }

    /// Set one of the world's own images (its icon, header, background or
    /// map) from an image file, without sending its bytes through this
    /// conversation. Only whoever runs the world may. Two steps:
    ///
    /// 1. Call this with the world's id and `role`. It answers with a `url`,
    ///    good for one upload within 10 minutes.
    /// 2. Upload the file's raw bytes to that URL with its content type,
    ///    for example `curl -X PUT --data-binary @crest.webp -H
    ///    'Content-Type: image/webp' '<url>'`. The URL is the only
    ///    credential needed. The answer is JSON with the image (`id`,
    ///    `url`, `width`, `height`); a refusal says why in `message`
    ///    (expired or used URL: ask for a new one).
    ///
    /// The upload is the set: it replaces any image in that role. See them
    /// with `worldImages`; take one off with `removeWorldImage`. Images up to
    /// 25 MB; an icon is scaled to 512 px, a header or background to 2048,
    /// a map to 4096.
    #[graphql(directive = mcp::apply("scenery:write".to_owned(), None))]
    async fn request_world_image_upload(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        role: WorldImageRole,
    ) -> GraphQLResult<ImageUploadTicket> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (connection_id, origin) = caller_context(ctx);
        let asker = Asker {
            user_id: user.user_id,
            is_admin: user.is_admin,
            connection_id,
            origin: origin.as_deref(),
        };
        request_world_image_upload_impl(state, asker, world_id, role).await
    }

    /// Add an image file to a scene (a map to use as its background, or art
    /// to paste on it), without sending its bytes through this
    /// conversation. Three steps:
    ///
    /// 1. Call this with the scene's id (`kind` is `BACKGROUND` unless
    ///    given). It answers with a `url`, good for one upload within 10
    ///    minutes.
    /// 2. Upload the file's raw bytes to that URL with its content type,
    ///    for example `curl -X PUT --data-binary @crypt.webp -H
    ///    'Content-Type: image/webp' '<url>'`. The URL is the only
    ///    credential needed. The answer is JSON with the new image's `id`;
    ///    a refusal says why in `message` (expired or used URL: ask for a
    ///    new one).
    /// 3. To make it the scene's background, call `setSceneBackground` with
    ///    that `id` as `assetId`.
    ///
    /// See a scene's images with `sceneImages`. Images up to 50 MB; they
    /// are stored as WebP.
    #[graphql(directive = mcp::apply("scenery:write".to_owned(), None))]
    async fn request_scene_image_upload(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
        kind: Option<GraphQLCanvasImageAssetKind>,
    ) -> GraphQLResult<ImageUploadTicket> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (connection_id, origin) = caller_context(ctx);
        let asker = Asker {
            user_id: user.user_id,
            is_admin: user.is_admin,
            connection_id,
            origin: origin.as_deref(),
        };
        let kind = kind.unwrap_or(GraphQLCanvasImageAssetKind::Background);
        request_scene_image_upload_impl(state, asker, scene_id, kind).await
    }

    /// Make one of the scene's images its background (`assetId` from
    /// `sceneImages`, or from an upload through `requestSceneImageUpload`).
    /// `wallEdges` (default true) walls the image's edges, as the app does.
    /// Only whoever runs the world may, and not for the scene on the table
    /// while the world is being played.
    #[graphql(directive = mcp::apply("scenery:write".to_owned(), None))]
    async fn set_scene_background(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
        asset_id: Uuid,
        wall_edges: Option<bool>,
    ) -> GraphQLResult<SceneImage> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_scene_background_impl(
            state,
            user.user_id,
            user.is_admin,
            scene_id,
            asset_id,
            wall_edges.unwrap_or(true),
        )
        .await
    }

    /// Take the scene's background off; the image stays among its
    /// `sceneImages`. `false` if it had none. Not for the scene on the table
    /// while the world is being played.
    #[graphql(directive = mcp::apply("content:delete".to_owned(), None))]
    async fn clear_scene_background(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        clear_scene_background_impl(state, user.user_id, user.is_admin, scene_id).await
    }

    /// Remove an image uploaded to a lore entry (`loreImageId` from
    /// `loreEntryImages`). Refused while the entry's text shows it; if it
    /// was the entry's cover or lead image, that is taken off too.
    #[graphql(directive = mcp::apply("content:delete".to_owned(), None))]
    async fn remove_lore_image(
        &self,
        ctx: &Context<'_>,
        lore_image_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        remove_lore_image_impl(state, user.user_id, user.is_admin, lore_image_id).await
    }
}

#[cfg(test)]
#[path = "image_assets_tests.rs"]
mod tests;
