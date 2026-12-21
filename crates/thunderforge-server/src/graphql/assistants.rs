//! Spec 107 US3 (contracts/graphql.md): the person's side of connecting an
//! assistant (consent, the connections list) and the Game Master's side (a
//! world's capabilities). None of it is a tool: all of it is in
//! `ACCOUNT_AND_ADMIN`.
//!
//! The rules are async functions over one connection, tested in
//! `assistants_tests.rs`; the resolvers only find the caller and hand over.

use std::collections::{BTreeSet, HashMap};

use async_graphql::{ComplexObject, Context, Enum, InputObject, Object, Result, SimpleObject};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use sqlx::Connection as _;
use uuid::Uuid;

use super::helpers::{app_state, authenticated_user};
use super::mutations_sheet_import::GraphQLUserSummary;
use super::mutations_staged_content::GraphQLActorSummary;
use crate::auth::world_membership::actor_in_world_pg;
use crate::connection_refusals::refused_assistant as refused;
use crate::mcp::grant::{Perspective, WorldCapabilities, world_capabilities_pg};
use crate::mcp::oauth::store::{ApprovedWorld, ConsentRequest};
use crate::mcp::oauth::store_pg;
use crate::mcp::scopes::{SCOPES, is_known};
use crate::state::AppState;

// ---------------------------------------------------------------------------
// Rules
// ---------------------------------------------------------------------------

/// One world the person may connect, with what is offered there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldChoice {
    pub world_id: Uuid,
    pub name: String,
    pub runs: bool,
    pub game_master_offered: bool,
    /// The person's claimed characters, when characters are offered here.
    pub characters: Vec<(Uuid, String)>,
}

/// The worlds the person belongs to, with what each one's capabilities
/// let them connect as. A world that offers nothing is left out.
pub async fn offered_worlds(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Vec<WorldChoice>, sqlx::Error> {
    let mut ids: BTreeSet<Uuid> = sqlx::query_scalar!(
        "SELECT world_id FROM world_members WHERE user_id = $1",
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    ids.extend(
        sqlx::query_scalar!("SELECT id FROM worlds WHERE created_by = $1", user_id)
            .fetch_all(&mut *conn)
            .await?,
    );
    let mut choices = Vec::new();
    for world_id in ids {
        let runs = actor_in_world_pg(conn, user_id, false, world_id)
            .await
            .runs_the_world();
        let caps = world_capabilities_pg(conn, world_id).await?;
        let characters_offered = if runs {
            caps.game_masters_connect
        } else {
            caps.players_connect
        };
        let characters = if !characters_offered {
            Vec::new()
        } else if runs {
            own_characters(conn, user_id, world_id).await?
        } else {
            claimed_characters(conn, user_id, world_id).await?
        };
        let game_master_offered = runs && caps.game_masters_connect;
        if !game_master_offered && characters.is_empty() {
            continue;
        }
        let name = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
            .fetch_one(&mut *conn)
            .await?;
        choices.push(WorldChoice {
            world_id,
            name,
            runs,
            game_master_offered,
            characters,
        });
    }
    choices.sort_by_key(|c| c.name.to_lowercase());
    Ok(choices)
}

/// A Game Master's own characters: the player characters they made that no
/// player has claimed. A Game Master never claims one (spec 027), so these
/// are the characters they play themselves.
async fn own_characters(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT id, label FROM world_actors
         WHERE world_id = $1 AND owned_by = $2 AND is_npc = false
           AND id NOT IN (SELECT actor_id FROM world_actor_claims)
         ORDER BY label ASC",
        world_id,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|r| (r.id, r.label))
    .collect())
}

async fn claimed_characters(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT a.id, a.label FROM world_actor_claims c
         JOIN world_members m ON m.id = c.world_member_id
         JOIN world_actors a ON a.id = c.actor_id
         WHERE m.user_id = $1 AND m.world_id = $2 AND a.world_id = $2
         ORDER BY a.label ASC",
        user_id,
        world_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|r| (r.id, r.label))
    .collect())
}

/// What the person asked for one world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldAsk {
    pub world_id: Uuid,
    pub perspective: Perspective,
    pub actor_id: Option<Uuid>,
}

/// Checks the person's choices against what is offered them now.
pub async fn check_choices(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    asks: &[WorldAsk],
) -> Result<Vec<ApprovedWorld>, String> {
    if asks.is_empty() {
        return Err("Choose at least one world.".to_owned());
    }
    let offered: HashMap<Uuid, WorldChoice> = offered_worlds(conn, user_id)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|c| (c.world_id, c))
        .collect();
    let mut seen = BTreeSet::new();
    let mut approved = Vec::new();
    for ask in asks {
        if !seen.insert(ask.world_id) {
            return Err("Each world may be chosen once.".to_owned());
        }
        let Some(choice) = offered.get(&ask.world_id) else {
            return Err("One of those worlds does not allow assistants like this one.".to_owned());
        };
        match ask.perspective {
            Perspective::GameMaster if choice.game_master_offered => approved.push(ApprovedWorld {
                world_id: ask.world_id,
                perspective: Perspective::GameMaster,
                actor_id: None,
            }),
            Perspective::GameMaster => {
                return Err(format!(
                    "You cannot connect as Game Master in {}.",
                    choice.name
                ));
            }
            Perspective::Character => {
                let Some(actor) = ask.actor_id else {
                    return Err("Choose which character.".to_owned());
                };
                if !choice.characters.iter().any(|(id, _)| *id == actor) {
                    return Err(format!(
                        "That character is not yours to connect in {}.",
                        choice.name
                    ));
                }
                approved.push(ApprovedWorld {
                    world_id: ask.world_id,
                    perspective: Perspective::Character,
                    actor_id: Some(actor),
                });
            }
        }
    }
    Ok(approved)
}

/// The scopes the person kept, which must be among those asked for.
pub fn check_scopes(request: &ConsentRequest, kept: &[String]) -> Result<Vec<String>, String> {
    let asked: BTreeSet<String> = request.scopes().into_iter().collect();
    let kept: BTreeSet<String> = kept.iter().cloned().collect();
    if kept.is_empty() {
        return Err("Keep at least one permission.".to_owned());
    }
    if let Some(extra) = kept.iter().find(|s| !is_known(s) || !asked.contains(*s)) {
        return Err(format!("`{extra}` was not asked for."));
    }
    Ok(kept.into_iter().collect())
}

/// Ends one of the person's own connections. `false` when it is not theirs
/// or has already ended.
pub async fn revoke_own(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let theirs = sqlx::query_scalar!(
        "SELECT id FROM assistant_connections WHERE id = $1 AND user_id = $2",
        connection_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .is_some();
    if !theirs {
        // Spec 124 (R5): answered as for no connection, and recorded.
        refused(conn, user_id, "graphql.revokeAssistantConnection").await;
        return Ok(false);
    }
    Ok(store_pg::revoke_connection_pg(conn, connection_id, "person", now).await? == 1)
}

/// Stores a world's capabilities, and takes away what a connect capability
/// turned off no longer allows (FR-027). A write capability turned off keeps
/// the connections: their writes are refused at the next call.
pub async fn set_capabilities(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    by: Uuid,
    next: WorldCapabilities,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let mut tx = conn.begin().await?;
    sqlx::query!(
        "INSERT INTO world_assistant_capabilities
           (world_id, players_connect, players_write, game_masters_connect,
            gm_character_write, updated_by, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (world_id) DO UPDATE SET
           players_connect = $2, players_write = $3, game_masters_connect = $4,
           gm_character_write = $5, updated_by = $6, updated_at = $7",
        world_id,
        next.players_connect,
        next.players_write,
        next.game_masters_connect,
        next.gm_character_write,
        by,
        now,
    )
    .execute(&mut *tx)
    .await?;
    if next.players_connect && next.game_masters_connect {
        tx.commit().await?;
        return Ok(());
    }
    let rows = sqlx::query!(
        "SELECT w.connection_id, w.perspective, c.user_id
         FROM assistant_connection_worlds w
         JOIN assistant_connections c ON c.id = w.connection_id
         WHERE w.world_id = $1",
        world_id,
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in rows {
        let runs = actor_in_world_pg(&mut tx, row.user_id, false, world_id)
            .await
            .runs_the_world();
        let allowed = match Perspective::parse(&row.perspective) {
            Some(Perspective::GameMaster) => next.game_masters_connect,
            Some(Perspective::Character) if runs => next.game_masters_connect,
            Some(Perspective::Character) => next.players_connect,
            None => false,
        };
        if !allowed {
            sqlx::query!(
                "DELETE FROM assistant_connection_worlds
                 WHERE connection_id = $1 AND world_id = $2",
                row.connection_id,
                world_id,
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}

/// Who changed a world's capabilities last, and when.
pub async fn capabilities_changed_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Option<(Uuid, DateTime<Utc>)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT updated_by, updated_at FROM world_assistant_capabilities WHERE world_id = $1",
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|r| (r.updated_by, r.updated_at)))
}

/// The start of `now`'s month, in UTC.
pub fn month_start(now: DateTime<Utc>) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .single()
        .expect("the first of a month exists")
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum AssistantPerspective {
    GameMaster,
    Character,
}

impl From<AssistantPerspective> for Perspective {
    fn from(p: AssistantPerspective) -> Self {
        match p {
            AssistantPerspective::GameMaster => Perspective::GameMaster,
            AssistantPerspective::Character => Perspective::Character,
        }
    }
}

impl From<Perspective> for AssistantPerspective {
    fn from(p: Perspective) -> Self {
        match p {
            Perspective::GameMaster => AssistantPerspective::GameMaster,
            Perspective::Character => AssistantPerspective::Character,
        }
    }
}

#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantScope {
    pub id: String,
    pub explanation: String,
}

fn scope_words(ids: impl IntoIterator<Item = String>) -> Vec<AssistantScope> {
    ids.into_iter()
        .map(|id| {
            let explanation = SCOPES
                .iter()
                .find(|(s, _)| *s == id)
                .map(|(_, e)| (*e).to_owned())
                .unwrap_or_default();
            AssistantScope { id, explanation }
        })
        .collect()
}

#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantWorldChoice {
    pub world_id: Uuid,
    pub name: String,
    pub game_master_offered: bool,
    pub characters: Vec<GraphQLActorSummary>,
    /// Whether an assistant connected here may write, as this person, under
    /// the world's capabilities today; the consent page notes it when not.
    pub writing_allowed: bool,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantConsentRequest {
    pub id: Uuid,
    pub client_name: String,
    /// Shown so the person sees where they will be sent.
    pub redirect_host: String,
    pub requested_scopes: Vec<AssistantScope>,
    pub worlds: Vec<AssistantWorldChoice>,
    pub expires_at: DateTime<Utc>,
}

#[derive(InputObject, Debug, Clone)]
pub struct AssistantWorldGrantInput {
    pub world_id: Uuid,
    pub perspective: AssistantPerspective,
    pub actor_id: Option<Uuid>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantConnectionWorld {
    pub world_id: Uuid,
    pub name: String,
    pub perspective: AssistantPerspective,
    pub character: Option<GraphQLActorSummary>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantCall {
    pub tool: String,
    pub outcome: String,
    pub at: DateTime<Utc>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantCallPage {
    pub calls: Vec<AssistantCall>,
    /// Pass as `after` for the next page; null on the last.
    pub next_cursor: Option<String>,
}

#[derive(SimpleObject, Debug, Clone, Default)]
pub struct AssistantUsage {
    pub content_writes: i32,
    pub bytes_written: i32,
    pub this_month_bytes: i32,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct AssistantConnection {
    pub id: Uuid,
    /// Whose it is: each field below that reads more checks it (spec 124 R9).
    #[graphql(skip)]
    pub user_id: Uuid,
    pub client_name: String,
    pub scopes: Vec<AssistantScope>,
    pub worlds: Vec<AssistantConnectionWorld>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
}

/// A connection's worlds, by name, with the character each reads as.
pub async fn connection_worlds(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
) -> Result<Vec<AssistantConnectionWorld>, sqlx::Error> {
    let worlds = sqlx::query!(
        "SELECT w.world_id, worlds.name, w.perspective, w.actor_id
         FROM assistant_connection_worlds w
         JOIN worlds ON worlds.id = w.world_id
         WHERE w.connection_id = $1
         ORDER BY worlds.name ASC",
        connection_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut shown = Vec::with_capacity(worlds.len());
    for row in worlds {
        let Some(perspective) = Perspective::parse(&row.perspective) else {
            continue;
        };
        let character = match row.actor_id {
            Some(actor) => {
                sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", actor)
                    .fetch_optional(&mut *conn)
                    .await?
                    .map(|label| GraphQLActorSummary { id: actor, label })
            }
            None => None,
        };
        shown.push(AssistantConnectionWorld {
            world_id: row.world_id,
            name: row.name,
            perspective: perspective.into(),
            character,
        });
    }
    Ok(shown)
}

pub const MAX_CALL_PAGE: i32 = 100;

/// One page of a connection's calls, newest first. The cursor is an offset.
pub async fn call_page(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    first: i32,
    after: Option<&str>,
) -> Result<AssistantCallPage, sqlx::Error> {
    let first = first.clamp(1, MAX_CALL_PAGE) as i64;
    let offset = after
        .and_then(|a| a.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let mut rows = sqlx::query!(
        "SELECT tool, outcome, at FROM assistant_calls
         WHERE connection_id = $1
         ORDER BY at DESC, id DESC
         OFFSET $2 LIMIT $3",
        connection_id,
        offset,
        first + 1,
    )
    .fetch_all(&mut *conn)
    .await?;
    let more = rows.len() as i64 > first;
    rows.truncate(first as usize);
    Ok(AssistantCallPage {
        calls: rows
            .into_iter()
            .map(|r| AssistantCall {
                tool: r.tool,
                outcome: r.outcome,
                at: r.at,
            })
            .collect(),
        next_cursor: more.then(|| (offset + first).to_string()),
    })
}

/// What a connection has written, in all and this month.
pub async fn usage(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> Result<AssistantUsage, sqlx::Error> {
    let all = sqlx::query!(
        r#"SELECT count(*) AS "writes!", sum(bytes) AS bytes
           FROM content_ai_writes WHERE connection_id = $1"#,
        connection_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let month = sqlx::query_scalar!(
        "SELECT sum(bytes) FROM content_ai_writes WHERE connection_id = $1 AND at >= $2",
        connection_id,
        month_start(now),
    )
    .fetch_one(&mut *conn)
    .await?;
    // Books brought in through import links count too (R12).
    let imported = crate::mcp::import_link::imported_bytes(conn, connection_id, None).await?;
    let imported_month =
        crate::mcp::import_link::imported_bytes(conn, connection_id, Some(month_start(now)))
            .await?;
    let clamp = |n: i64| n.min(i32::MAX as i64) as i32;
    Ok(AssistantUsage {
        content_writes: clamp(all.writes),
        bytes_written: clamp(all.bytes.unwrap_or(0) + imported),
        this_month_bytes: clamp(month.unwrap_or(0) + imported_month),
    })
}

#[ComplexObject]
impl AssistantConnection {
    async fn recent_calls(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = 20)] first: i32,
        after: Option<String>,
    ) -> Result<AssistantCallPage> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        if user != self.user_id {
            refused(&mut conn, user, "graphql.assistantConnection.recentCalls").await;
            return Ok(AssistantCallPage {
                calls: Vec::new(),
                next_cursor: None,
            });
        }
        call_page(&mut conn, self.id, first, after.as_deref())
            .await
            .map_err(message)
    }

    async fn usage(&self, ctx: &Context<'_>) -> Result<AssistantUsage> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        if user != self.user_id {
            refused(&mut conn, user, "graphql.assistantConnection.usage").await;
            return Ok(AssistantUsage::default());
        }
        usage(&mut conn, self.id, Utc::now()).await.map_err(message)
    }
}

/// The person's live connections, newest first.
pub async fn my_connections(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Vec<AssistantConnection>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT id, client_name, scopes AS "scopes: Vec<Option<String>>",
                  created_at, last_used_at
           FROM assistant_connections
           WHERE user_id = $1 AND revoked_at IS NULL
           ORDER BY created_at DESC"#,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let shown = connection_worlds(conn, row.id).await?;
        out.push(AssistantConnection {
            id: row.id,
            user_id,
            client_name: row.client_name,
            scopes: scope_words(row.scopes.into_iter().flatten()),
            worlds: shown,
            created_at: row.created_at,
            last_used_at: row.last_used_at,
        });
    }
    Ok(out)
}

#[derive(SimpleObject, Debug, Clone)]
pub struct WorldAssistantCapabilities {
    pub players_connect: bool,
    pub players_write: bool,
    pub game_masters_connect: bool,
    pub gm_character_write: bool,
    /// Who changed them last: shown to those who run the world, null to
    /// players and while they are the defaults.
    pub updated_by: Option<GraphQLUserSummary>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(InputObject, Debug, Clone, Copy)]
pub struct WorldAssistantCapabilitiesInput {
    pub players_connect: bool,
    pub players_write: bool,
    pub game_masters_connect: bool,
    pub gm_character_write: bool,
}

/// A world's capabilities as the viewer may see them: who changed them last
/// only for those who run the world (`runs`).
pub async fn capabilities_for_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    runs: bool,
) -> Result<WorldAssistantCapabilities, sqlx::Error> {
    let caps = world_capabilities_pg(conn, world_id).await?;
    let (updated_by, updated_at) = match (runs, capabilities_changed_pg(conn, world_id).await?) {
        (true, Some((by, at))) => (
            Some(
                crate::sheet_import::records::person_pg(conn, by)
                    .await?
                    .into(),
            ),
            Some(at),
        ),
        _ => (None, None),
    };
    Ok(WorldAssistantCapabilities {
        players_connect: caps.players_connect,
        players_write: caps.players_write,
        game_masters_connect: caps.game_masters_connect,
        gm_character_write: caps.gm_character_write,
        updated_by,
        updated_at,
    })
}

// ---------------------------------------------------------------------------
// Resolvers
// ---------------------------------------------------------------------------

async fn connection(state: &AppState) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))
}

fn message(e: impl std::fmt::Display) -> async_graphql::Error {
    async_graphql::Error::new(e.to_string())
}

async fn gate(state: &AppState, user_id: Uuid) -> Result<()> {
    match crate::mcp::access::may_connect(state, user_id).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(refusal)) => Err(async_graphql::Error::new(refusal.message())),
        Err(e) => Err(async_graphql::Error::new(e)),
    }
}

fn host_of(uri: &str) -> String {
    url::Url::parse(uri)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(str::to_owned)
                .or_else(|| Some(format!("{}:", u.scheme())))
        })
        .unwrap_or_else(|| uri.to_owned())
}

/// The request as the consent page shows it to `user_id`.
pub async fn consent_view(
    conn: &mut sqlx::PgConnection,
    request: &ConsentRequest,
    user_id: Uuid,
) -> Result<AssistantConsentRequest, sqlx::Error> {
    let client_name = sqlx::query_scalar!(
        "SELECT client_name FROM assistant_clients WHERE id = $1",
        request.client_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let mut worlds = Vec::new();
    for choice in offered_worlds(conn, user_id).await? {
        let caps = world_capabilities_pg(conn, choice.world_id).await?;
        worlds.push(AssistantWorldChoice {
            world_id: choice.world_id,
            name: choice.name,
            game_master_offered: choice.game_master_offered,
            characters: choice
                .characters
                .into_iter()
                .map(|(id, label)| GraphQLActorSummary { id, label })
                .collect(),
            // A Game Master's own perspective writes as they may; their
            // character and a player's writes follow the capabilities.
            writing_allowed: if choice.runs {
                true
            } else {
                caps.players_write
            },
        });
    }
    Ok(AssistantConsentRequest {
        id: request.id,
        client_name,
        redirect_host: host_of(&request.redirect_uri),
        requested_scopes: scope_words(request.scopes()),
        worlds,
        expires_at: request.expires_at,
    })
}

/// A link into the book import, for the assistant to hand its person (R14).
#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantImportLink {
    /// Where the person opens it, signed in as themselves.
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

/// What an opened import link leads to.
#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantImportRedeemed {
    /// The world to switch the imported book on in.
    pub world_id: Uuid,
    pub world_name: String,
}

/// The instance's public origin, which the executor puts on every call so a
/// link it hands out is whole (`THUNDERFORGE_PUBLIC_URL`).
#[derive(Debug, Clone)]
pub struct PublicOrigin(pub String);

#[derive(Default)]
pub struct AssistantQuery;

#[Object]
impl AssistantQuery {
    /// A link to import a book (a PDF, read in the person's own browser) for
    /// this world. Hand it to the person: it works for them alone, once,
    /// within 30 minutes. Read the book afterwards with `compendiumEntries`.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::SOURCE_WRITE.to_owned(), None))]
    async fn assistant_import_link(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> Result<AssistantImportLink> {
        authenticated_user(ctx)?;
        // Only through an assistant's connection, never a session: the link
        // is attributed to that connection.
        let call = ctx
            .data_opt::<crate::mcp::grant::McpCall>()
            .ok_or_else(|| async_graphql::Error::new("Only an assistant asks for an import link."))?
            .clone();
        let origin = ctx
            .data_opt::<PublicOrigin>()
            .map(|o| o.0.trim_end_matches('/').to_owned())
            .unwrap_or_default();
        let mut conn = connection(app_state(ctx)?).await?;
        let (token, expires_at) = crate::mcp::import_link::issue(
            &mut conn,
            call.connection_id,
            call.user_id,
            world_id,
            Utc::now(),
        )
        .await
        .map_err(message)?;
        Ok(AssistantImportLink {
            url: format!("{origin}/library?import={token}&world={world_id}"),
            expires_at,
        })
    }

    /// The worlds this connection may use, with how it reads each (as the
    /// Game Master, or as one character). Start here: every other tool
    /// takes one of these world ids.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::WORLD_READ.to_owned(), None))]
    async fn assistant_worlds(&self, ctx: &Context<'_>) -> Result<Vec<AssistantConnectionWorld>> {
        authenticated_user(ctx)?;
        let call = ctx
            .data_opt::<crate::mcp::grant::McpCall>()
            .ok_or_else(|| async_graphql::Error::new("Only an assistant's connection has worlds."))?
            .connection_id;
        let mut conn = connection(app_state(ctx)?).await?;
        connection_worlds(&mut conn, call).await.map_err(message)
    }

    /// A consent request waiting for the signed-in person; null once it is
    /// expired, decided or opened by someone else.
    async fn assistant_consent_request(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
    ) -> Result<Option<AssistantConsentRequest>> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        match store_pg::open_request_pg(&mut conn, id, user, Utc::now())
            .await
            .map_err(message)?
        {
            Some(request) => consent_view(&mut conn, &request, user)
                .await
                .map(Some)
                .map_err(message),
            None => Ok(None),
        }
    }

    /// The person's connected assistants.
    async fn my_assistant_connections(
        &self,
        ctx: &Context<'_>,
    ) -> Result<Vec<AssistantConnection>> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        my_connections(&mut conn, user).await.map_err(message)
    }
}

#[derive(Default)]
pub struct AssistantMutation;

#[Object]
impl AssistantMutation {
    /// Opens an import link, once, for the person it was made for.
    async fn redeem_assistant_import_link(
        &self,
        ctx: &Context<'_>,
        token: String,
    ) -> Result<AssistantImportRedeemed> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        let redeemed = crate::mcp::import_link::redeem(&mut conn, &token, user, Utc::now())
            .await
            .map_err(message)?
            .map_err(|refusal| async_graphql::Error::new(refusal.message()))?;
        Ok(AssistantImportRedeemed {
            world_id: redeemed.world_id,
            world_name: redeemed.world_name,
        })
    }

    /// Records the book an opened import link led to, so its size counts in
    /// the connection's usage. `false` when nothing was recorded.
    async fn attribute_assistant_import(
        &self,
        ctx: &Context<'_>,
        token: String,
        compendium_id: Uuid,
    ) -> Result<bool> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        crate::mcp::import_link::attribute(&mut conn, &token, user, compendium_id)
            .await
            .map_err(message)
    }

    /// Approves a consent request; the URL to send the person back to.
    async fn approve_assistant_consent(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        worlds: Vec<AssistantWorldGrantInput>,
        scopes: Vec<String>,
    ) -> Result<String> {
        let user = authenticated_user(ctx)?.user_id;
        let state = app_state(ctx)?;
        gate(state, user).await?;
        let asks: Vec<WorldAsk> = worlds
            .into_iter()
            .map(|w| WorldAsk {
                world_id: w.world_id,
                perspective: w.perspective.into(),
                actor_id: w.actor_id,
            })
            .collect();
        let mut conn = connection(state).await?;
        let now = Utc::now();
        let request = store_pg::open_request_pg(&mut conn, id, user, now)
            .await
            .map_err(message)?
            .ok_or_else(|| message("This request has expired or was already answered."))?;
        let scopes = check_scopes(&request, &scopes).map_err(message)?;
        let approved = check_choices(&mut conn, user, &asks)
            .await
            .map_err(message)?;
        store_pg::approve_pg(&mut conn, &request, user, &approved, &scopes, now)
            .await
            .map_err(message)
    }

    /// Declines a consent request; the URL to send the person back to.
    async fn decline_assistant_consent(&self, ctx: &Context<'_>, id: Uuid) -> Result<String> {
        let user = authenticated_user(ctx)?.user_id;
        let mut conn = connection(app_state(ctx)?).await?;
        let now = Utc::now();
        let request = store_pg::open_request_pg(&mut conn, id, user, now)
            .await
            .map_err(message)?
            .ok_or_else(|| message("This request has expired or was already answered."))?;
        store_pg::decline_pg(&mut conn, &request, now)
            .await
            .map_err(message)
    }

    /// Ends one of the person's connections at once.
    async fn revoke_assistant_connection(&self, ctx: &Context<'_>, id: Uuid) -> Result<bool> {
        let user = authenticated_user(ctx)?.user_id;
        let state = app_state(ctx)?;
        let mut conn = connection(state).await?;
        let revoked = revoke_own(&mut conn, user, id, Utc::now())
            .await
            .map_err(message)?;
        if revoked {
            // Spec 124 (R1): refused here at once; other processes hear
            // the ending from the database.
            state.assistant_grants.forget_connection(id);
        }
        Ok(revoked)
    }

    /// Sets a world's assistant capabilities. For those who run the world.
    async fn set_world_assistant_capabilities(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        input: WorldAssistantCapabilitiesInput,
    ) -> Result<WorldAssistantCapabilities> {
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        let state = app_state(ctx)?;
        if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id)
            .await?
        {
            return Err(async_graphql::Error::new(
                "Only this world's Owner and Game Masters decide what assistants may do here.",
            ));
        }
        let next = WorldCapabilities {
            players_connect: input.players_connect,
            players_write: input.players_write,
            game_masters_connect: input.game_masters_connect,
            gm_character_write: input.gm_character_write,
        };
        let mut conn = connection(state).await?;
        set_capabilities(&mut conn, world_id, user_id, next, Utc::now())
            .await
            .map_err(message)?;
        capabilities_for_pg(&mut conn, world_id, true)
            .await
            .map_err(message)
    }
}

#[cfg(test)]
#[path = "assistants_tests.rs"]
mod tests;
