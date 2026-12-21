//! What a world's Discord channel hears, chosen by its Game Master (spec 123
//! T045, T046, US8, FR-060): the post choices, and posting a recap.
//!
//! Both are assistant tools, Game Master only (FR-071, research D9). Neither
//! is gated by a pause: they change what a channel is told, not play.

use async_graphql::{Context, Error, InputObject, Object, Result as GraphQLResult, SimpleObject};
use sqlx::PgConnection;
use thunderforge_discord_protocol::{PostChoices, PostKind};
use uuid::Uuid;

use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::state::AppState;

/// Which happenings a world's channel hears.
#[derive(SimpleObject, InputObject, Debug, Clone, Copy, PartialEq, Eq)]
#[graphql(name = "DiscordPostChoices", input_name = "DiscordPostChoicesInput")]
pub struct GraphQLPostChoices {
    pub rolls: bool,
    pub sessions: bool,
    pub recaps: bool,
    pub joins: bool,
}

impl From<PostChoices> for GraphQLPostChoices {
    fn from(c: PostChoices) -> Self {
        Self {
            rolls: c.rolls,
            sessions: c.sessions,
            recaps: c.recaps,
            joins: c.joins,
        }
    }
}

impl From<GraphQLPostChoices> for PostChoices {
    fn from(c: GraphQLPostChoices) -> Self {
        Self {
            rolls: c.rolls,
            sessions: c.sessions,
            recaps: c.recaps,
            joins: c.joins,
        }
    }
}

/// What posting a recap came to.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct RecapDiscordPost {
    pub recap_id: Uuid,
    /// Queued for the channel now; false when it was posted before (a recap
    /// posts once) or the world's channel does not hear recaps.
    pub queued: bool,
}

pub const ONLY_THE_GM: &str =
    "Only the world's Game Master chooses what its Discord channel hears.";
pub const NOT_REGISTERED: &str = "This world is not registered in a Discord server.";
pub const RECAPS_OFF: &str =
    "This world's Discord channel does not hear recaps: switch recaps on in Connections first.";

async fn require_gm(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<()> {
    if crate::auth::world_membership::is_dm_of_world_on(conn, user_id, is_admin, world_id).await {
        Ok(())
    } else {
        Err(Error::new(ONLY_THE_GM))
    }
}

/// Set `world_id`'s post choices, as its Game Master. Kept with the
/// registration; refused when the world is not registered.
pub async fn set_post_choices_pg(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    choices: PostChoices,
) -> GraphQLResult<PostChoices> {
    require_gm(conn, user_id, is_admin, world_id).await?;
    let stored = sqlx::query_scalar!(
        "UPDATE discord_registrations SET post_choices = $2 WHERE world_id = $1
         RETURNING post_choices",
        world_id,
        choices.to_json(),
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| Error::new(NOT_REGISTERED))?;
    Ok(PostChoices::from_json(&stored))
}

/// Post recap `recap_id` to its world's channel, as its Game Master. Once:
/// asking again queues nothing.
pub async fn post_recap_pg(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    recap_id: Uuid,
) -> GraphQLResult<RecapDiscordPost> {
    let recap = sqlx::query!(
        "SELECT world_id, number, title, body FROM world_session_recaps WHERE id = $1",
        recap_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| Error::new("No such recap"))?;
    require_gm(conn, user_id, is_admin, recap.world_id).await?;
    let registered = sqlx::query_scalar!(
        "SELECT state FROM discord_registrations WHERE world_id = $1",
        recap.world_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    if registered.as_deref() != Some("registered") {
        return Err(Error::new(NOT_REGISTERED));
    }
    if !crate::discord::post_sources::world_posts(conn, state, recap.world_id, PostKind::Recap)
        .await?
    {
        return Err(Error::new(RECAPS_OFF));
    }
    let text = crate::discord::post_sources::recap_text(
        recap.world_id,
        recap_id,
        recap.number,
        &recap.title,
        &recap.body,
    );
    let queued = crate::discord::posts::queue_post(
        conn,
        recap.world_id,
        &format!("recap:{recap_id}"),
        PostKind::Recap,
        &text,
    )
    .await?;
    Ok(RecapDiscordPost {
        recap_id,
        queued: queued.is_some(),
    })
}

/// Whether `world_id` posts to a Discord channel now: the flag is on and
/// the world is registered and not broken. The app shows "Post to Discord"
/// only then.
pub async fn posts_to_discord_pg(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
) -> Result<bool, sqlx::Error> {
    // Notices always post, so this asks only "registered, and the flag on".
    crate::discord::post_sources::world_posts(conn, state, world_id, PostKind::Notice).await
}

async fn connection(state: &AppState) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

#[derive(Default)]
pub struct DiscordPostsQuery;

#[Object]
impl DiscordPostsQuery {
    /// Spec 123: whether this world posts to a Discord channel now (the
    /// feature on, the world registered and not broken). Game Master only.
    async fn world_posts_to_discord(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = connection(state).await?;
        require_gm(&mut conn, user.user_id, user.is_admin, world_id).await?;
        Ok(posts_to_discord_pg(&mut conn, state, world_id).await?)
    }
}

#[derive(Default)]
pub struct DiscordPostsMutation;

#[Object]
impl DiscordPostsMutation {
    /// Choose which happenings the world's Discord channel hears: rolls,
    /// session starts and ends, recaps, members joining (Game Master only;
    /// the world must be registered). A roll for the Game Master only is
    /// never posted; one for their eyes is posted as players see it.
    #[graphql(directive = mcp::apply(crate::mcp::scopes::CONNECTIONS_WRITE.to_owned(), None))]
    async fn set_discord_post_choices(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        choices: GraphQLPostChoices,
    ) -> GraphQLResult<GraphQLPostChoices> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = connection(state).await?;
        set_post_choices_pg(
            &mut conn,
            user.user_id,
            user.is_admin,
            world_id,
            choices.into(),
        )
        .await
        .map(Into::into)
    }

    /// Post a session recap to the world's Discord channel, as every player
    /// reads it (Game Master only; the world must be registered and hear
    /// recaps). A recap is posted once.
    #[graphql(directive = mcp::apply(crate::mcp::scopes::CONNECTIONS_WRITE.to_owned(), None))]
    async fn post_recap_to_discord(
        &self,
        ctx: &Context<'_>,
        recap_id: Uuid,
    ) -> GraphQLResult<RecapDiscordPost> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = connection(state).await?;
        post_recap_pg(&mut conn, state, user.user_id, user.is_admin, recap_id).await
    }
}
