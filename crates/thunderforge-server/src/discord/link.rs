//! Linking a Discord account to a ThunderForge account (spec 123 US6,
//! research D4, FR-020 to FR-022).
//!
//! A signed-in person starts at [`START_PATH`]; the server sends them to
//! Discord's consent screen asking for `identify` only, with a single-use
//! `state` bound to them and a PKCE challenge; Discord returns them to
//! [`CALLBACK_PATH`], where the code is exchanged with the instance's own
//! Discord application (client id and secret from the settings, never the
//! bot token, FR-003) for the account's id, and the link is stored. The
//! access token is used once and dropped: a link keeps the Discord account's
//! id and name, nothing that acts for it.
//!
//! One Discord account belongs to one ThunderForge account (FR-020): a
//! second person is refused, told nothing about whose it is. Signing in with
//! Discord, where it is a sign-in provider, links it too (FR-022). Deleting
//! the account deletes the link (`ON DELETE CASCADE`).
//!
//! Not an assistant tool: linking is OAuth consent (Constitution VIII's named
//! exception).

use axum::Router;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use chrono::{Duration, Utc};
use serde::Deserialize;
use sqlx::PgConnection;
use thunderforge_axum_oauth::authorize::{AuthorizeRequest, build_authorize_url};
use thunderforge_axum_oauth::pkce::{code_challenge_from_verifier, generate_code_verifier};
use tower_cookies::Cookies;
use uuid::Uuid;

use crate::settings::features::DISCORD_COMPANION;
use crate::state::AppState;

/// Where a signed-in person starts linking (under `/api`).
pub const START_PATH: &str = "/settings/connections/discord/link";
/// Where Discord returns them (under `/api`).
pub const CALLBACK_PATH: &str = "/authentication/discord/link/callback";
/// The Discord section of the account's Connections page.
pub const RETURN_PATH: &str = "/settings/connections";
/// How long a link being made stays valid.
const SESSION_MINUTES: i64 = 10;
/// The only scope asked for: who the account is.
const SCOPE: &str = "identify";

/// Where Discord's OAuth endpoints are. `THUNDERFORGE_DISCORD_API_URL`
/// points them at a stand-in for tests and e2e; production never sets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordApi {
    pub authorize_url: String,
    pub token_url: String,
    pub me_url: String,
}

impl DiscordApi {
    /// Discord itself.
    pub fn discord() -> Self {
        Self {
            authorize_url: "https://discord.com/oauth2/authorize".to_owned(),
            token_url: "https://discord.com/api/oauth2/token".to_owned(),
            me_url: "https://discord.com/api/users/@me".to_owned(),
        }
    }

    /// A stand-in serving the same paths under `base`.
    pub fn at(base: &str) -> Self {
        let base = base.trim_end_matches('/');
        Self {
            authorize_url: format!("{base}/oauth2/authorize"),
            token_url: format!("{base}/oauth2/token"),
            me_url: format!("{base}/users/@me"),
        }
    }

    pub fn from_env() -> Self {
        crate::settings::registry::read_env("THUNDERFORGE_DISCORD_API_URL")
            .map(|base| Self::at(&base))
            .unwrap_or_else(Self::discord)
    }
}

/// The instance's Discord application, as an OAuth client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordClient {
    pub client_id: String,
    pub client_secret: String,
}

impl DiscordClient {
    /// From `discord.client_id` and `discord.client_secret`; `None` until
    /// both are set.
    pub async fn from_settings(state: &AppState) -> Option<Self> {
        let settings = crate::settings::resolver::resolve_all(state).await.ok()?;
        let value = |key: &str| {
            settings
                .value(key)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            client_id: value("discord.client_id")?,
            client_secret: value("discord.client_secret")?,
        })
    }
}

/// A Discord account, as Discord vouched for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordIdentity {
    pub id: String,
    pub display_name: String,
}

/// What storing a link did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linked {
    Linked,
    /// That Discord account was already this person's.
    AlreadyTheirs,
}

/// Why a link was not made. Each is one word on the way back to the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkRefused {
    /// No such state, used, or expired: one answer for all three, so a
    /// guesser learns nothing.
    NotValid,
    /// Someone else began it.
    NotYours,
    /// The Discord account is another person's (FR-020). Says nothing more.
    Taken,
    /// Discord refused or could not be reached.
    Discord(String),
    Database(String),
}

impl LinkRefused {
    /// The `discord=` word the page reads.
    pub fn word(&self) -> &'static str {
        match self {
            LinkRefused::Taken => "taken",
            LinkRefused::NotValid | LinkRefused::NotYours => "expired",
            LinkRefused::Discord(_) | LinkRefused::Database(_) => "failed",
        }
    }
}

impl From<sqlx::Error> for LinkRefused {
    fn from(e: sqlx::Error) -> Self {
        LinkRefused::Database(e.to_string())
    }
}

/// Begin a link for `user_id`: the state and PKCE verifier, stored.
///
/// The state is v4 (no timestamp to narrow a guess); it alone stands
/// between a callback and an account.
pub async fn begin(
    conn: &mut PgConnection,
    user_id: Uuid,
    redirect_uri: &str,
) -> Result<(String, String), sqlx::Error> {
    let state = Uuid::new_v4().simple().to_string();
    let verifier = generate_code_verifier();
    let expires_at = Utc::now() + Duration::minutes(SESSION_MINUTES);
    sqlx::query!(
        "INSERT INTO discord_link_sessions (state, user_id, code_verifier, redirect_uri, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
        state,
        user_id,
        verifier,
        redirect_uri,
        expires_at,
    )
    .execute(&mut *conn)
    .await?;
    // Old, unused ones go as new ones are made.
    sqlx::query!("DELETE FROM discord_link_sessions WHERE expires_at < now() - interval '1 day'")
        .execute(&mut *conn)
        .await?;
    Ok((state, verifier))
}

/// Discord's consent screen for a link begun with `state` and `verifier`.
pub fn authorize_url(
    api: &DiscordApi,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    verifier: &str,
) -> Option<String> {
    build_authorize_url(&AuthorizeRequest {
        authorization_url: &api.authorize_url,
        client_id,
        redirect_uri,
        scopes: &[SCOPE.to_owned()],
        state,
        code_challenge: &code_challenge_from_verifier(verifier),
    })
    .ok()
}

/// Take the state back: single use, unexpired, and begun by `returning`.
/// The verifier and redirect URI it was begun with.
pub async fn consume(
    conn: &mut PgConnection,
    state: &str,
    returning: Uuid,
) -> Result<(String, String), LinkRefused> {
    let row = sqlx::query!(
        "UPDATE discord_link_sessions SET consumed_at = now()
         WHERE state = $1 AND consumed_at IS NULL AND expires_at > now()
         RETURNING user_id, code_verifier, redirect_uri",
        state
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(LinkRefused::NotValid)?;
    if row.user_id != returning {
        return Err(LinkRefused::NotYours);
    }
    Ok((row.code_verifier, row.redirect_uri))
}

/// Store `identity` as `user_id`'s Discord link, replacing a link to another
/// Discord account they had. Refused when the account is someone else's.
pub async fn store(
    conn: &mut PgConnection,
    user_id: Uuid,
    identity: &DiscordIdentity,
) -> Result<Linked, LinkRefused> {
    let holder = sqlx::query_scalar!(
        "SELECT user_id FROM discord_links WHERE discord_user_id = $1",
        identity.id
    )
    .fetch_optional(&mut *conn)
    .await?;
    match holder {
        Some(holder) if holder != user_id => return Err(LinkRefused::Taken),
        Some(_) => {
            sqlx::query!(
                "UPDATE discord_links SET display_name = $2 WHERE user_id = $1",
                user_id,
                identity.display_name
            )
            .execute(&mut *conn)
            .await?;
            return Ok(Linked::AlreadyTheirs);
        }
        None => {}
    }
    let stored = sqlx::query!(
        "INSERT INTO discord_links (user_id, discord_user_id, display_name, linked_at)
         VALUES ($1, $2, $3, now())
         ON CONFLICT (user_id) DO UPDATE
         SET discord_user_id = EXCLUDED.discord_user_id,
             display_name = EXCLUDED.display_name,
             linked_at = now()",
        user_id,
        identity.id,
        identity.display_name,
    )
    .execute(&mut *conn)
    .await;
    match stored {
        Ok(_) => Ok(Linked::Linked),
        // Linked to someone else between the read and the write.
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(LinkRefused::Taken),
        Err(e) => Err(e.into()),
    }
}

/// FR-022: a person signed in with Discord (a sign-in provider). Links that
/// Discord account to them unless either side is already linked. Whether it
/// is now their link.
pub async fn link_from_sign_in(
    conn: &mut PgConnection,
    user_id: Uuid,
    identity: &DiscordIdentity,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "INSERT INTO discord_links (user_id, discord_user_id, display_name, linked_at)
         VALUES ($1, $2, $3, now())
         ON CONFLICT DO NOTHING",
        user_id,
        identity.id,
        identity.display_name,
    )
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM discord_links WHERE user_id = $1 AND discord_user_id = $2)",
        user_id,
        identity.id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(false))
}

/// [`link_from_sign_in`] after a Discord sign-in, when the feature is on.
/// Never fails the sign-in: a link not made is logged, and the person can
/// link from their Connections page.
pub async fn link_on_sign_in(state: &AppState, user_id: Uuid, identity: &DiscordIdentity) {
    if !crate::settings::flag_on(state, DISCORD_COMPANION)
        .await
        .unwrap_or(false)
    {
        return;
    }
    let linked = match crate::db::acquire(&state.pg).await {
        Ok(mut conn) => link_from_sign_in(&mut conn, user_id, identity).await,
        Err(e) => Err(e),
    };
    if let Err(e) = linked {
        tracing::warn!(error = %e, "linking Discord on sign-in failed");
    }
}

/// Remove `user_id`'s link. Whether there was one. Nothing they did through
/// it is undone; requests not yet decided are refused as `not_linked`.
pub async fn unlink(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query!("DELETE FROM discord_links WHERE user_id = $1", user_id)
            .execute(conn)
            .await?
            .rows_affected()
            > 0,
    )
}

/// Ask Discord who `code` belongs to.
pub async fn fetch_identity(
    api: &DiscordApi,
    client: &DiscordClient,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<DiscordIdentity, String> {
    let http = reqwest::Client::new();
    let token = http
        .post(&api.token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|e| format!("token request: {e}"))?;
    if !token.status().is_success() {
        return Err(format!("token request answered {}", token.status()));
    }
    let token: serde_json::Value = token
        .json()
        .await
        .map_err(|e| format!("token response: {e}"))?;
    let access = token
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("no access token")?;
    let me = http
        .get(&api.me_url)
        .bearer_auth(access)
        .send()
        .await
        .map_err(|e| format!("identity request: {e}"))?;
    if !me.status().is_success() {
        return Err(format!("identity request answered {}", me.status()));
    }
    let me: serde_json::Value = me
        .json()
        .await
        .map_err(|e| format!("identity response: {e}"))?;
    identity_from_me(&me).ok_or_else(|| "no account id".to_owned())
}

/// The account in Discord's `/users/@me` answer.
pub fn identity_from_me(me: &serde_json::Value) -> Option<DiscordIdentity> {
    let id = me.get("id")?.as_str()?.to_owned();
    let name = |key: &str| {
        me.get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let display_name = name("global_name")
        .or_else(|| name("username"))
        .unwrap_or_default();
    Some(DiscordIdentity { id, display_name })
}

/// Finish a link: the state, then Discord, then the row. No connection is
/// held while Discord answers.
pub async fn complete(
    state: &AppState,
    api: &DiscordApi,
    client: &DiscordClient,
    returning: Uuid,
    state_token: &str,
    code: &str,
) -> Result<Linked, LinkRefused> {
    let (verifier, redirect_uri) = {
        let mut conn = crate::db::acquire(&state.pg).await?;
        consume(&mut conn, state_token, returning).await?
    };
    let identity = fetch_identity(api, client, code, &verifier, &redirect_uri)
        .await
        .map_err(LinkRefused::Discord)?;
    let mut conn = crate::db::acquire(&state.pg).await?;
    store(&mut conn, returning, &identity).await
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(START_PATH, get(start))
        .route(CALLBACK_PATH, get(callback))
}

/// Back to the account's Connections page, saying how it went.
fn back(word: &str) -> Response {
    Redirect::to(&format!("{RETURN_PATH}?discord={word}#discord")).into_response()
}

async fn start(State(state): State<AppState>, cookies: Cookies, headers: HeaderMap) -> Response {
    let Ok(user) = crate::auth_middleware::resolve_authenticated_user(&state, &cookies).await
    else {
        return Redirect::to("/login").into_response();
    };
    if !crate::settings::flag_on(&state, DISCORD_COMPANION)
        .await
        .unwrap_or(false)
    {
        return back("off");
    }
    let Some(client) = DiscordClient::from_settings(&state).await else {
        return back("unconfigured");
    };
    let redirect_uri = format!(
        "{}/api{CALLBACK_PATH}",
        crate::static_files::world_preview::origin(&headers)
    );
    let begun = match crate::db::acquire(&state.pg).await {
        Ok(mut conn) => begin(&mut conn, user.user_id, &redirect_uri).await,
        Err(e) => Err(e),
    };
    let Ok((state_token, verifier)) = begun else {
        return back("failed");
    };
    match authorize_url(
        &DiscordApi::from_env(),
        &client.client_id,
        &redirect_uri,
        &state_token,
        &verifier,
    ) {
        Some(url) => Redirect::to(&url).into_response(),
        None => back("failed"),
    }
}

#[derive(Debug, Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback(
    State(state): State<AppState>,
    cookies: Cookies,
    Query(query): Query<CallbackQuery>,
) -> Response {
    // The person said no on Discord's screen.
    if query.error.is_some() {
        return back("refused");
    }
    let (Some(code), Some(state_token)) = (query.code, query.state) else {
        return back("expired");
    };
    let Ok(user) = crate::auth_middleware::resolve_authenticated_user(&state, &cookies).await
    else {
        return back("expired");
    };
    if !crate::settings::flag_on(&state, DISCORD_COMPANION)
        .await
        .unwrap_or(false)
    {
        return back("off");
    }
    let Some(client) = DiscordClient::from_settings(&state).await else {
        return back("unconfigured");
    };
    match complete(
        &state,
        &DiscordApi::from_env(),
        &client,
        user.user_id,
        &state_token,
        &code,
    )
    .await
    {
        Ok(_) => back("linked"),
        Err(refused) => {
            if let LinkRefused::Discord(why) | LinkRefused::Database(why) = &refused {
                tracing::warn!(error = %why, "linking a Discord account failed");
            }
            back(refused.word())
        }
    }
}
