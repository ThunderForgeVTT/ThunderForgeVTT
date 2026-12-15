//! Spec 107 US3 (contracts/graphql.md): the person's side of connecting an
//! assistant (consent, the connections list) and the Game Master's side (a
//! world's capabilities). None of it is a tool: all of it is in
//! `ACCOUNT_AND_ADMIN`.
//!
//! The rules are synchronous functions over one connection, tested in
//! `assistants_tests.rs`; the resolvers only find the caller and hand over.

use std::collections::{BTreeSet, HashMap};

use async_graphql::{ComplexObject, Context, Enum, InputObject, Object, Result, SimpleObject};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use super::helpers::{app_state, authenticated_user};
use super::mutations_sheet_import::GraphQLUserSummary;
use super::mutations_staged_content::GraphQLActorSummary;
use crate::auth::world_membership::actor_in_world;
use crate::mcp::grant::{Perspective, WorldCapabilities, world_capabilities};
use crate::mcp::oauth::store::{self, ApprovedWorld, ConsentRequest};
use crate::mcp::scopes::{SCOPES, is_known};
use crate::schema::{
    assistant_calls, assistant_connection_worlds, assistant_connections, content_ai_writes,
    world_actor_claims, world_actors, world_assistant_capabilities, world_members, worlds,
};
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
pub fn offered_worlds(conn: &mut PgConnection, user_id: Uuid) -> QueryResult<Vec<WorldChoice>> {
    let mut ids: BTreeSet<Uuid> = world_members::table
        .filter(world_members::user_id.eq(user_id))
        .select(world_members::world_id)
        .load::<Uuid>(conn)?
        .into_iter()
        .collect();
    ids.extend(
        worlds::table
            .filter(worlds::created_by.eq(user_id))
            .select(worlds::id)
            .load::<Uuid>(conn)?,
    );
    let mut choices = Vec::new();
    for world_id in ids {
        let runs = actor_in_world(conn, user_id, false, world_id).runs_the_world();
        let caps = world_capabilities(conn, world_id)?;
        let characters_offered = if runs {
            caps.game_masters_connect
        } else {
            caps.players_connect
        };
        let characters = if !characters_offered {
            Vec::new()
        } else if runs {
            own_characters(conn, user_id, world_id)?
        } else {
            claimed_characters(conn, user_id, world_id)?
        };
        let game_master_offered = runs && caps.game_masters_connect;
        if !game_master_offered && characters.is_empty() {
            continue;
        }
        let name: String = worlds::table
            .find(world_id)
            .select(worlds::name)
            .first(conn)?;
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
fn own_characters(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> QueryResult<Vec<(Uuid, String)>> {
    let claimed = world_actor_claims::table.select(world_actor_claims::actor_id);
    world_actors::table
        .filter(world_actors::world_id.eq(world_id))
        .filter(world_actors::owned_by.eq(user_id))
        .filter(world_actors::is_npc.eq(false))
        .filter(diesel::dsl::not(world_actors::id.eq_any(claimed)))
        .select((world_actors::id, world_actors::label))
        .order(world_actors::label.asc())
        .load(conn)
}

fn claimed_characters(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> QueryResult<Vec<(Uuid, String)>> {
    world_actor_claims::table
        .inner_join(world_members::table)
        .inner_join(world_actors::table)
        .filter(world_members::user_id.eq(user_id))
        .filter(world_members::world_id.eq(world_id))
        .filter(world_actors::world_id.eq(world_id))
        .select((world_actors::id, world_actors::label))
        .order(world_actors::label.asc())
        .load(conn)
}

/// What the person asked for one world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldAsk {
    pub world_id: Uuid,
    pub perspective: Perspective,
    pub actor_id: Option<Uuid>,
}

/// Checks the person's choices against what is offered them now.
pub fn check_choices(
    conn: &mut PgConnection,
    user_id: Uuid,
    asks: &[WorldAsk],
) -> Result<Vec<ApprovedWorld>, String> {
    if asks.is_empty() {
        return Err("Choose at least one world.".to_owned());
    }
    let offered: HashMap<Uuid, WorldChoice> = offered_worlds(conn, user_id)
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
pub fn revoke_own(
    conn: &mut PgConnection,
    user_id: Uuid,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<bool> {
    let theirs = assistant_connections::table
        .find(connection_id)
        .filter(assistant_connections::user_id.eq(user_id))
        .select(assistant_connections::id)
        .first::<Uuid>(conn)
        .optional()?
        .is_some();
    Ok(theirs && store::revoke_connection(conn, connection_id, "person", now)? == 1)
}

/// Stores a world's capabilities, and takes away what a connect capability
/// turned off no longer allows (FR-027). A write capability turned off keeps
/// the connections: their writes are refused at the next call.
pub fn set_capabilities(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    next: WorldCapabilities,
    now: DateTime<Utc>,
) -> QueryResult<()> {
    conn.transaction(|conn| {
        diesel::insert_into(world_assistant_capabilities::table)
            .values((
                world_assistant_capabilities::world_id.eq(world_id),
                world_assistant_capabilities::players_connect.eq(next.players_connect),
                world_assistant_capabilities::players_write.eq(next.players_write),
                world_assistant_capabilities::game_masters_connect.eq(next.game_masters_connect),
                world_assistant_capabilities::gm_character_write.eq(next.gm_character_write),
                world_assistant_capabilities::updated_by.eq(by),
                world_assistant_capabilities::updated_at.eq(now),
            ))
            .on_conflict(world_assistant_capabilities::world_id)
            .do_update()
            .set((
                world_assistant_capabilities::players_connect.eq(next.players_connect),
                world_assistant_capabilities::players_write.eq(next.players_write),
                world_assistant_capabilities::game_masters_connect.eq(next.game_masters_connect),
                world_assistant_capabilities::gm_character_write.eq(next.gm_character_write),
                world_assistant_capabilities::updated_by.eq(by),
                world_assistant_capabilities::updated_at.eq(now),
            ))
            .execute(conn)?;
        if next.players_connect && next.game_masters_connect {
            return Ok(());
        }
        let rows: Vec<(Uuid, String, Uuid)> = assistant_connection_worlds::table
            .inner_join(assistant_connections::table)
            .filter(assistant_connection_worlds::world_id.eq(world_id))
            .select((
                assistant_connection_worlds::connection_id,
                assistant_connection_worlds::perspective,
                assistant_connections::user_id,
            ))
            .load(conn)?;
        for (connection_id, perspective, user_id) in rows {
            let runs = actor_in_world(conn, user_id, false, world_id).runs_the_world();
            let allowed = match Perspective::parse(&perspective) {
                Some(Perspective::GameMaster) => next.game_masters_connect,
                Some(Perspective::Character) if runs => next.game_masters_connect,
                Some(Perspective::Character) => next.players_connect,
                None => false,
            };
            if !allowed {
                diesel::delete(
                    assistant_connection_worlds::table
                        .filter(assistant_connection_worlds::connection_id.eq(connection_id))
                        .filter(assistant_connection_worlds::world_id.eq(world_id)),
                )
                .execute(conn)?;
            }
        }
        Ok(())
    })
}

/// Who changed a world's capabilities last, and when.
pub fn capabilities_changed(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> QueryResult<Option<(Uuid, DateTime<Utc>)>> {
    world_assistant_capabilities::table
        .find(world_id)
        .select((
            world_assistant_capabilities::updated_by,
            world_assistant_capabilities::updated_at,
        ))
        .first(conn)
        .optional()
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
    pub client_name: String,
    pub scopes: Vec<AssistantScope>,
    pub worlds: Vec<AssistantConnectionWorld>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
}

/// A connection's worlds, by name, with the character each reads as.
pub fn connection_worlds(
    conn: &mut PgConnection,
    connection_id: Uuid,
) -> QueryResult<Vec<AssistantConnectionWorld>> {
    let worlds: Vec<(Uuid, String, String, Option<Uuid>)> = assistant_connection_worlds::table
        .inner_join(worlds::table)
        .filter(assistant_connection_worlds::connection_id.eq(connection_id))
        .select((
            assistant_connection_worlds::world_id,
            worlds::name,
            assistant_connection_worlds::perspective,
            assistant_connection_worlds::actor_id,
        ))
        .order(worlds::name.asc())
        .load(conn)?;
    let mut shown = Vec::with_capacity(worlds.len());
    for (world_id, name, perspective, actor_id) in worlds {
        let Some(perspective) = Perspective::parse(&perspective) else {
            continue;
        };
        let character = match actor_id {
            Some(actor) => world_actors::table
                .find(actor)
                .select(world_actors::label)
                .first::<String>(conn)
                .optional()?
                .map(|label| GraphQLActorSummary { id: actor, label }),
            None => None,
        };
        shown.push(AssistantConnectionWorld {
            world_id,
            name,
            perspective: perspective.into(),
            character,
        });
    }
    Ok(shown)
}

pub const MAX_CALL_PAGE: i32 = 100;

/// One page of a connection's calls, newest first. The cursor is an offset.
pub fn call_page(
    conn: &mut PgConnection,
    connection_id: Uuid,
    first: i32,
    after: Option<&str>,
) -> QueryResult<AssistantCallPage> {
    let first = first.clamp(1, MAX_CALL_PAGE) as i64;
    let offset = after
        .and_then(|a| a.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let mut rows: Vec<(String, String, DateTime<Utc>)> = assistant_calls::table
        .filter(assistant_calls::connection_id.eq(connection_id))
        .order((assistant_calls::at.desc(), assistant_calls::id.desc()))
        .select((
            assistant_calls::tool,
            assistant_calls::outcome,
            assistant_calls::at,
        ))
        .offset(offset)
        .limit(first + 1)
        .load(conn)?;
    let more = rows.len() as i64 > first;
    rows.truncate(first as usize);
    Ok(AssistantCallPage {
        calls: rows
            .into_iter()
            .map(|(tool, outcome, at)| AssistantCall { tool, outcome, at })
            .collect(),
        next_cursor: more.then(|| (offset + first).to_string()),
    })
}

/// What a connection has written, in all and this month.
pub fn usage(
    conn: &mut PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<AssistantUsage> {
    let (writes, bytes): (i64, Option<i64>) = content_ai_writes::table
        .filter(content_ai_writes::connection_id.eq(connection_id))
        .select((
            diesel::dsl::count_star(),
            diesel::dsl::sum(content_ai_writes::bytes),
        ))
        .first(conn)?;
    let month: Option<i64> = content_ai_writes::table
        .filter(content_ai_writes::connection_id.eq(connection_id))
        .filter(content_ai_writes::at.ge(month_start(now)))
        .select(diesel::dsl::sum(content_ai_writes::bytes))
        .first(conn)?;
    // Books brought in through import links count too (R12).
    let imported = crate::mcp::import_link::imported_bytes(conn, connection_id, None)?;
    let imported_month =
        crate::mcp::import_link::imported_bytes(conn, connection_id, Some(month_start(now)))?;
    let clamp = |n: i64| n.min(i32::MAX as i64) as i32;
    Ok(AssistantUsage {
        content_writes: clamp(writes),
        bytes_written: clamp(bytes.unwrap_or(0) + imported),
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
        let id = self.id;
        blocking(app_state(ctx)?, move |conn| {
            call_page(conn, id, first, after.as_deref())
        })
        .await
    }

    async fn usage(&self, ctx: &Context<'_>) -> Result<AssistantUsage> {
        let id = self.id;
        blocking(app_state(ctx)?, move |conn| usage(conn, id, Utc::now())).await
    }
}

/// The person's live connections, newest first.
pub fn my_connections(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> QueryResult<Vec<AssistantConnection>> {
    let rows: Vec<(
        Uuid,
        String,
        Vec<Option<String>>,
        DateTime<Utc>,
        DateTime<Utc>,
    )> = assistant_connections::table
        .filter(assistant_connections::user_id.eq(user_id))
        .filter(assistant_connections::revoked_at.is_null())
        .order(assistant_connections::created_at.desc())
        .select((
            assistant_connections::id,
            assistant_connections::client_name,
            assistant_connections::scopes,
            assistant_connections::created_at,
            assistant_connections::last_used_at,
        ))
        .load(conn)?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, client_name, scopes, created_at, last_used_at) in rows {
        let shown = connection_worlds(conn, id)?;
        out.push(AssistantConnection {
            id,
            client_name,
            scopes: scope_words(scopes.into_iter().flatten()),
            worlds: shown,
            created_at,
            last_used_at,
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

/// A world's capabilities as `viewer` may see them.
pub fn capabilities_for(
    conn: &mut PgConnection,
    world_id: Uuid,
    runs: bool,
) -> QueryResult<WorldAssistantCapabilities> {
    let caps = world_capabilities(conn, world_id)?;
    let (updated_by, updated_at) = match (runs, capabilities_changed(conn, world_id)?) {
        (true, Some((by, at))) => (
            Some(crate::sheet_import::records::person(conn, by)?.into()),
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

pub(crate) async fn blocking<T: Send + 'static, E: std::fmt::Display + Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&mut PgConnection) -> std::result::Result<T, E> + Send + 'static,
) -> Result<T> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || work(&mut conn))
        .await
        .map_err(|_| async_graphql::Error::new("Failed to spawn blocking task"))?
        .map_err(|e| async_graphql::Error::new(e.to_string()))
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
pub fn consent_view(
    conn: &mut PgConnection,
    request: &ConsentRequest,
    user_id: Uuid,
) -> QueryResult<AssistantConsentRequest> {
    let client_name: String = crate::schema::assistant_clients::table
        .find(request.client_id)
        .select(crate::schema::assistant_clients::client_name)
        .first(conn)?;
    let worlds = offered_worlds(conn, user_id)?
        .into_iter()
        .map(|choice| {
            let caps = world_capabilities(conn, choice.world_id)?;
            Ok(AssistantWorldChoice {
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
            })
        })
        .collect::<QueryResult<Vec<_>>>()?;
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
        let (token, expires_at) = blocking(app_state(ctx)?, move |conn| {
            crate::mcp::import_link::issue(
                conn,
                call.connection_id,
                call.user_id,
                world_id,
                Utc::now(),
            )
        })
        .await?;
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
        blocking(app_state(ctx)?, move |conn| connection_worlds(conn, call)).await
    }

    /// A consent request waiting for the signed-in person; null once it is
    /// expired, decided or opened by someone else.
    async fn assistant_consent_request(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
    ) -> Result<Option<AssistantConsentRequest>> {
        let user = authenticated_user(ctx)?.user_id;
        blocking(app_state(ctx)?, move |conn| {
            match store::open_request(conn, id, user, Utc::now())? {
                Some(request) => consent_view(conn, &request, user).map(Some),
                None => Ok::<_, diesel::result::Error>(None),
            }
        })
        .await
    }

    /// The person's connected assistants.
    async fn my_assistant_connections(
        &self,
        ctx: &Context<'_>,
    ) -> Result<Vec<AssistantConnection>> {
        let user = authenticated_user(ctx)?.user_id;
        blocking(app_state(ctx)?, move |conn| my_connections(conn, user)).await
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
        let redeemed = blocking(app_state(ctx)?, move |conn| {
            crate::mcp::import_link::redeem(conn, &token, user, Utc::now())
        })
        .await?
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
        blocking(app_state(ctx)?, move |conn| {
            crate::mcp::import_link::attribute(conn, &token, user, compendium_id)
        })
        .await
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
        blocking(state, move |conn| {
            let now = Utc::now();
            let request = store::open_request(conn, id, user, now)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "This request has expired or was already answered.".to_owned())?;
            let scopes = check_scopes(&request, &scopes)?;
            let approved = check_choices(conn, user, &asks)?;
            store::approve(conn, &request, user, &approved, &scopes, now).map_err(|e| e.to_string())
        })
        .await
    }

    /// Declines a consent request; the URL to send the person back to.
    async fn decline_assistant_consent(&self, ctx: &Context<'_>, id: Uuid) -> Result<String> {
        let user = authenticated_user(ctx)?.user_id;
        blocking(app_state(ctx)?, move |conn| {
            let now = Utc::now();
            let request = store::open_request(conn, id, user, now)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "This request has expired or was already answered.".to_owned())?;
            store::decline(conn, &request, now).map_err(|e| e.to_string())
        })
        .await
    }

    /// Ends one of the person's connections at once.
    async fn revoke_assistant_connection(&self, ctx: &Context<'_>, id: Uuid) -> Result<bool> {
        let user = authenticated_user(ctx)?.user_id;
        blocking(app_state(ctx)?, move |conn| {
            revoke_own(conn, user, id, Utc::now())
        })
        .await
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
        blocking(state, move |conn| {
            set_capabilities(conn, world_id, user_id, next, Utc::now())?;
            capabilities_for(conn, world_id, true)
        })
        .await
    }
}

#[cfg(test)]
#[path = "assistants_tests.rs"]
mod tests;
