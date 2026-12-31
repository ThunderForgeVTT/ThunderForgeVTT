//! A character's sheet through GraphQL (contracts/graphql.md), for the sheet
//! panel and for assistants. Every operation needs the right to set the
//! character's art, reading included (FR-003, FR-020).

use async_graphql::{Context, Enum, InputObject, Object, Result as GraphQLResult, SimpleObject};
use sqlx::PgConnection;
use uuid::Uuid;

use super::depicted::{self, Depicted, DepictedAs};
use super::uses::Kind;
use super::{
    Caller, ENTITY_TYPE, MAX_SUBJECT, MAX_WORDS, ask, database, graphql_views, may_change_sheet,
    refusal, store, text, url,
};
use crate::graphql::helpers::app_state;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::image_generation::admission::Requester;
use crate::image_generation::graphql::{ImageGenerationTargetInput, requester};
use crate::image_generation::targets::TargetKind;
use crate::mcp::directive::mcp;
use crate::settings::features;
use crate::state::AppState;

/// What a picture can be painted from.
#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum PictureReferenceKind {
    /// A character's reference sheet; `id` is the character's.
    Sheet,
    /// One view of a location; `id` is the view's.
    View,
}

/// One character or place to paint from.
#[derive(InputObject, Debug, Clone)]
pub struct PictureReferenceInput {
    pub kind: PictureReferenceKind,
    pub id: Uuid,
}

impl PictureReferenceInput {
    pub fn asked(&self) -> (Kind, Uuid) {
        let kind = match self.kind {
            PictureReferenceKind::Sheet => Kind::Sheet,
            PictureReferenceKind::View => Kind::View,
        };
        (kind, self.id)
    }
}

/// An approved reference picture.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct ReferencePicture {
    pub version_id: Uuid,
    /// Counts up with every picture approved or uploaded.
    pub version: i32,
    pub url: String,
    pub width: i32,
    pub height: i32,
}

/// A character's reference sheet: the approved picture later pictures of
/// the character are painted from.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct ActorReferenceSheet {
    pub actor_id: Uuid,
    /// What the character is, in a few words; the generator reads it in
    /// place of the character's name. Null before the first sheet.
    pub subject: Option<String>,
    /// Whether the character is a woman, a man or something else. Null when
    /// nobody has said yet: ask the person, and set it with
    /// `updateActorReferenceSheet`. Until then pictures may guess.
    pub depicted_as: Option<DepictedAs>,
    /// The person's own words for something else.
    pub depicted_words: Option<String>,
    /// Set when `subject` plainly says otherwise than `depictedAs`: pass it
    /// on.
    pub notice: Option<String>,
    /// Null when the character has no approved sheet.
    pub picture: Option<ReferencePicture>,
    /// Words to start a drawing from: your last portrait request for the
    /// character, else its description. Change them freely.
    pub suggested_words: String,
    /// Whether a sheet can be started from the current portrait
    /// (`fromPortrait` on `generateImage`).
    pub has_portrait: bool,
}

/// A reference worth using for a picture of the target asked about.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct SuggestedReference {
    pub kind: PictureReferenceKind,
    pub id: Uuid,
    pub name: String,
    pub picture: ReferencePicture,
}

pub(super) async fn require_on(state: &AppState) -> GraphQLResult<()> {
    let on = features::flag_on(state, features::PICTURE_REFERENCES)
        .await
        .map_err(async_graphql::Error::new)?;
    if on { Ok(()) } else { Err(ask::feature_off()) }
}

/// Refuses whoever may not set this character's art. An assistant connected
/// as one character reaches that character only.
async fn authorize(state: &AppState, who: &Requester, actor_id: Uuid) -> GraphQLResult<()> {
    require_on(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let world = sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database)?;
    // One that does not exist is refused below, as one held by another is.
    let caller = ask::caller(&mut conn, who, world.unwrap_or_else(Uuid::nil)).await?;
    may_change_sheet(&mut conn, caller, actor_id)
        .await?
        .map_err(|refusal| refusal.into_error())
}

/// [`authorize`], for a change: refused while the world is paused too.
async fn authorize_change(state: &AppState, who: &Requester, actor_id: Uuid) -> GraphQLResult<()> {
    authorize(state, who, actor_id).await?;
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await
}

/// Refuses an upload before a ticket is issued for it; the short description
/// as it will be stored.
pub async fn authorize_upload(
    state: &AppState,
    who: &Requester,
    actor_id: Uuid,
    subject: &str,
) -> GraphQLResult<String> {
    authorize_change(state, who, actor_id).await?;
    text("The short description", subject, MAX_SUBJECT)
}

/// Stores an uploaded sheet, for the person its ticket was issued to and by
/// their rights now. It gets no generation record (FR-031).
pub async fn store_upload(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    subject: &str,
    depicted: Option<Depicted>,
    bytes: Vec<u8>,
) -> GraphQLResult<ReferencePicture> {
    let who = Requester {
        user_id,
        is_admin,
        connection_id: None,
        assistant_client: None,
    };
    let subject = authorize_upload(state, &who, actor_id, subject).await?;
    let owner = store::Owner::Sheet {
        actor_id,
        subject,
        depicted,
    };
    Ok(stored(
        store::approve(state, &owner, None, bytes, user_id).await?,
    ))
}

pub(super) fn stored(version: store::Version) -> ReferencePicture {
    ReferencePicture {
        version_id: version.id,
        version: version.version,
        url: url(version.id),
        width: version.width,
        height: version.height,
    }
}

async fn taken_down(conn: &mut PgConnection, version_id: Uuid) -> GraphQLResult<bool> {
    Ok(
        crate::moderation::effective_status_pg(conn, ENTITY_TYPE, version_id)
            .await
            .map_err(database)?
            .is_some(),
    )
}

/// The character's approved sheet, for someone already allowed to change it.
async fn picture(
    conn: &mut PgConnection,
    actor_id: Uuid,
) -> GraphQLResult<Option<ReferencePicture>> {
    let current = sqlx::query_scalar!(
        "SELECT current_version_id FROM actor_reference_sheets WHERE actor_id = $1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .flatten();
    picture_of(conn, current).await
}

/// A sheet's or view's current picture. One taken down is not shown: it
/// cannot be used.
pub(super) async fn picture_of(
    conn: &mut PgConnection,
    version_id: Option<Uuid>,
) -> GraphQLResult<Option<ReferencePicture>> {
    let Some(version_id) = version_id else {
        return Ok(None);
    };
    let row = sqlx::query!(
        "SELECT version, width, height FROM picture_reference_versions
         WHERE id = $1 AND removed_at IS NULL",
        version_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?;
    let Some(row) = row else { return Ok(None) };
    if taken_down(conn, version_id).await? {
        return Ok(None);
    }
    Ok(Some(ReferencePicture {
        version_id,
        version: row.version,
        url: url(version_id),
        width: row.width,
        height: row.height,
    }))
}

async fn read(
    state: &AppState,
    user_id: Uuid,
    actor_id: Uuid,
) -> GraphQLResult<ActorReferenceSheet> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    // The person's own last request: another's words are theirs.
    let row = sqlx::query!(
        r#"SELECT a.description, s.subject AS "subject?",
                  s.depicted_as AS "depicted_as?", s.depicted_words AS "depicted_words?",
                  (SELECT j.prompt FROM image_generation_jobs j
                   WHERE j.target_kind = 'actor' AND j.target_id = a.id
                     AND j.target_role = 'portrait' AND j.requested_by = $2
                   ORDER BY j.created_at DESC LIMIT 1) AS asked,
                  EXISTS (SELECT 1 FROM world_actor_images i
                          WHERE i.actor_id = a.id AND i.role = 'portrait') AS "has_portrait!"
           FROM world_actors a
           LEFT JOIN actor_reference_sheets s ON s.actor_id = a.id
           WHERE a.id = $1"#,
        actor_id,
        user_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .ok_or_else(|| refusal("NOT_FOUND", "Not found"))?;
    let words = row.asked.or(row.description).unwrap_or_default();
    let answer = Depicted::from_row(row.depicted_as.as_deref(), row.depicted_words);
    let notice = row
        .subject
        .as_deref()
        .and_then(|subject| depicted::notice(subject, answer.as_ref()));
    Ok(ActorReferenceSheet {
        actor_id,
        subject: row.subject,
        depicted_as: answer.as_ref().map(|a| a.depicted_as),
        notice: notice.map(str::to_owned),
        depicted_words: answer.and_then(|a| a.words),
        picture: picture(&mut conn, actor_id).await?,
        suggested_words: words.trim().chars().take(MAX_WORDS).collect(),
        has_portrait: row.has_portrait,
    })
}

/// What a picture of `target` is best painted from (FR-011): a character's
/// own sheet, or a location's first view that has a picture. Empty for anyone who may not change it, and never a refusal,
/// so that asking tells nobody that a sheet exists.
pub async fn suggested(
    state: &AppState,
    who: &Requester,
    world_id: Uuid,
    target: &ImageGenerationTargetInput,
) -> GraphQLResult<Vec<SuggestedReference>> {
    if !matches!(target.kind, TargetKind::Actor | TargetKind::LoreEntry)
        || require_on(state).await.is_err()
    {
        return Ok(Vec::new());
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let caller: Caller = ask::caller(&mut conn, who, world_id).await?;
    if target.kind == TargetKind::LoreEntry {
        let view = graphql_views::suggested(&mut conn, caller, world_id, target.id).await?;
        return Ok(view.into_iter().collect());
    }
    if may_change_sheet(&mut conn, caller, target.id)
        .await?
        .is_err()
    {
        return Ok(Vec::new());
    }
    let name = sqlx::query_scalar!(
        "SELECT label FROM world_actors WHERE id = $1 AND world_id = $2",
        target.id,
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?;
    let Some(name) = name else {
        return Ok(Vec::new());
    };
    Ok(picture(&mut conn, target.id)
        .await?
        .map(|picture| SuggestedReference {
            kind: PictureReferenceKind::Sheet,
            id: target.id,
            name,
            picture,
        })
        .into_iter()
        .collect())
}

#[derive(Default)]
pub struct PictureReferenceQuery;

#[Object]
impl PictureReferenceQuery {
    /// A character's reference sheet: the approved picture that keeps the
    /// character looking the same in every later picture. For whoever may
    /// set the character's art. When `picture` is null the character has
    /// none: offer to draw one with `generateImage` (target `ACTOR_SHEET`,
    /// once the person has said whether the character is a woman, a man or
    /// something else), or to upload one with
    /// `requestActorSheetUpload`. See the picture with
    /// `pictureReferenceLink`. Players are never told it exists: neither
    /// should you.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn actor_reference_sheet(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<ActorReferenceSheet> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        authorize(state, &who, actor_id).await?;
        read(state, who.user_id, actor_id).await
    }
}

#[derive(Default)]
pub struct PictureReferenceMutation;

#[Object]
impl PictureReferenceMutation {
    /// Correct the short description of what a character is ("a tall woman
    /// in dented silver plate"), 1-120 characters. The generator reads it in
    /// place of the character's name. `depictedAs` says whether the
    /// character is a woman, a man or something else (`depictedWords`: the
    /// person's own words for it, up to 60 characters), so that pictures
    /// stop guessing: ask the person, never guess it yourself. Left out, the
    /// answer stays. Pictures already made do not change.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn update_actor_reference_sheet(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        subject: String,
        depicted_as: Option<DepictedAs>,
        depicted_words: Option<String>,
    ) -> GraphQLResult<ActorReferenceSheet> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        authorize_change(state, &who, actor_id).await?;
        let subject = text("The short description", &subject, MAX_SUBJECT)?;
        let answer = depicted::Asked {
            depicted_as,
            words: depicted_words,
        }
        .read()?;
        {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            store::describe(&mut conn, actor_id, &subject, answer.as_ref(), who.user_id)
                .await
                .map_err(database)?;
        }
        read(state, who.user_id, actor_id).await
    }

    /// Remove a character's reference sheet. Later pictures can no longer be
    /// painted from it, and one still waiting to be painted from it ends;
    /// pictures already made stay as they are. `false` if there was none.
    /// To replace a sheet, approve or upload a new one instead.
    #[graphql(directive = mcp::apply("content:delete".to_owned(), None))]
    async fn remove_actor_reference_sheet(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        authorize_change(state, &who, actor_id).await?;
        store::remove_sheet(state, actor_id, who.user_id).await
    }
}
