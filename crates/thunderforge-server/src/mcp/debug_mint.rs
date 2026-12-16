//! `POST /api/test/assistant-connection`: a connection without the OAuth
//! dance, so e2e can test what an assistant sees before the dance exists
//! and without replaying it in every spec (spec 107 T031).
//!
//! # Why this is compiled out of a release build entirely
//!
//! It hands the signed-in session a bearer for any scopes it asks for,
//! skipping the consent page that is the person's say in the matter. A
//! runtime flag alone would be one environment variable away from that
//! reaching an exposed instance: set in the wrong `.env`, inherited by a
//! container, copied into a deploy script by someone who saw it in a test
//! harness.
//!
//! So there are two locks and they are different in kind, as for the auth
//! rate-limit bypass (`auth_middleware::rate_limit_disabled`).
//! `debug_assertions` means a `--release` binary does not contain this
//! route at all: no variable can enable what was never compiled. The
//! environment variable, `THUNDERFORGE_E2E_MINT_ASSISTANT=1`, means a debug
//! build still does not offer it by accident.
//!
//! It still mints only for the person signed in, into worlds and with a
//! perspective the person has: the grant is checked like any other.

use axum::Router;

use crate::state::AppState;

/// The route, when this build and this process allow it; otherwise none.
pub fn router() -> Option<Router<AppState>> {
    #[cfg(debug_assertions)]
    {
        enabled::router()
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

#[cfg(debug_assertions)]
mod enabled {
    use axum::extract::State;
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::{Extension, Json, Router};
    use serde::{Deserialize, Serialize};
    use sqlx::Connection as _;
    use uuid::Uuid;

    use crate::auth::world_membership::actor_in_world_pg;
    use crate::auth_middleware::AuthenticatedUser;
    use crate::mcp::grant::Perspective;
    use crate::mcp::oauth::tokens::issue_access_token_pg;
    use crate::mcp::scopes::parse_scopes;
    use crate::state::AppState;

    pub(super) fn router() -> Option<Router<AppState>> {
        let asked = std::env::var("THUNDERFORGE_E2E_MINT_ASSISTANT").ok();
        if !asked.is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
            return None;
        }
        eprintln!(
            "[mcp] ⚠️  THUNDERFORGE_E2E_MINT_ASSISTANT is set — /api/test/assistant-connection \
             mints assistant connections without consent. Debug builds only."
        );
        Some(Router::new().route("/test/assistant-connection", post(mint)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct MintWorld {
        world_id: Uuid,
        perspective: String,
        actor_id: Option<Uuid>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct MintRequest {
        scopes: String,
        worlds: Vec<MintWorld>,
        client_name: Option<String>,
    }

    enum MintError {
        Http(StatusCode, String),
        Db(sqlx::Error),
    }

    impl From<sqlx::Error> for MintError {
        fn from(e: sqlx::Error) -> Self {
            MintError::Db(e)
        }
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Minted {
        access_token: String,
        connection_id: Uuid,
    }

    async fn mint(
        State(state): State<AppState>,
        Extension(user): Extension<AuthenticatedUser>,
        Json(body): Json<MintRequest>,
    ) -> Result<Json<Minted>, (StatusCode, String)> {
        let bad = |e: String| (StatusCode::BAD_REQUEST, e);
        let scopes = parse_scopes(&body.scopes).map_err(bad)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "no DB connection".to_owned(),
            )
        })?;
        let scopes: Vec<String> = scopes.into_iter().collect();
        mint_in(&mut conn, user, body, scopes)
            .await
            .map_err(|e| match e {
                MintError::Http(status, text) => (status, text),
                MintError::Db(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
            })
    }

    async fn mint_in(
        conn: &mut sqlx::PgConnection,
        user: AuthenticatedUser,
        body: MintRequest,
        scopes: Vec<String>,
    ) -> Result<Json<Minted>, MintError> {
        let mut tx = conn.begin().await?;
        let mut worlds = Vec::new();
        for world in body.worlds {
            let perspective = Perspective::parse(&world.perspective).ok_or_else(|| {
                MintError::Http(
                    StatusCode::BAD_REQUEST,
                    format!("unknown perspective {}", world.perspective),
                )
            })?;
            let role = actor_in_world_pg(&mut tx, user.user_id, false, world.world_id)
                .await
                .role;
            let allowed = match perspective {
                Perspective::GameMaster => role.is_some_and(|r| r.runs_the_world()),
                Perspective::Character => role.is_some() && world.actor_id.is_some(),
            };
            if !allowed {
                return Err(MintError::Http(
                    StatusCode::FORBIDDEN,
                    format!("not yours to grant: {}", world.world_id),
                ));
            }
            worlds.push((world.world_id, perspective, world.actor_id));
        }
        let name = body
            .client_name
            .unwrap_or_else(|| "E2E assistant".to_owned());
        let client = sqlx::query_scalar!(
            "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
             VALUES ($1, $2, $3, 'dynamic') RETURNING id",
            format!("e2e-{}", Uuid::new_v4()),
            name,
            &["http://localhost/e2e".to_owned()] as &[String],
        )
        .fetch_one(&mut *tx)
        .await?;
        let connection_id = sqlx::query_scalar!(
            "INSERT INTO assistant_connections
               (user_id, client_id, client_name, scopes, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $1, $1) RETURNING id",
            user.user_id,
            client,
            name,
            &scopes,
        )
        .fetch_one(&mut *tx)
        .await?;
        for (world_id, perspective, actor_id) in worlds {
            sqlx::query!(
                "INSERT INTO assistant_connection_worlds
                   (connection_id, world_id, perspective, actor_id)
                 VALUES ($1, $2, $3, $4)",
                connection_id,
                world_id,
                perspective.as_str(),
                match perspective {
                    Perspective::GameMaster => None,
                    Perspective::Character => actor_id,
                },
            )
            .execute(&mut *tx)
            .await?;
        }
        let access_token =
            issue_access_token_pg(&mut tx, connection_id, chrono::Utc::now()).await?;
        tx.commit().await?;
        Ok(Json(Minted {
            access_token,
            connection_id,
        }))
    }
}

#[cfg(test)]
mod tests {
    /// A release build carries no route, whatever the environment says.
    #[cfg(not(debug_assertions))]
    #[test]
    fn a_release_build_has_no_mint_route() {
        // SAFETY: a test process; no other thread reads this variable.
        unsafe { std::env::set_var("THUNDERFORGE_E2E_MINT_ASSISTANT", "1") };
        assert!(super::router().is_none());
    }

    /// A debug build offers it only when asked.
    #[cfg(debug_assertions)]
    #[test]
    fn a_debug_build_offers_it_only_when_asked() {
        if std::env::var("THUNDERFORGE_E2E_MINT_ASSISTANT").is_err() {
            assert!(super::router().is_none());
        }
    }
}
