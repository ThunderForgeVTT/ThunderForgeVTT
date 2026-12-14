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
    use diesel::prelude::*;
    use serde::{Deserialize, Serialize};
    use uuid::Uuid;

    use crate::auth::world_membership::actor_in_world;
    use crate::auth_middleware::AuthenticatedUser;
    use crate::mcp::grant::Perspective;
    use crate::mcp::models::{AssistantConnectionWorld, NewAssistantConnection};
    use crate::mcp::oauth::tokens::issue_access_token;
    use crate::mcp::scopes::parse_scopes;
    use crate::schema::{assistant_clients, assistant_connection_worlds, assistant_connections};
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
        Db(diesel::result::Error),
    }

    impl From<diesel::result::Error> for MintError {
        fn from(e: diesel::result::Error) -> Self {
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
        let mut conn = state.db_pool.get().map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "no DB connection".to_owned(),
            )
        })?;
        tokio::task::spawn_blocking(move || {
            conn.transaction(|conn| {
                let mut worlds = Vec::new();
                for world in body.worlds {
                    let perspective = Perspective::parse(&world.perspective).ok_or_else(|| {
                        MintError::Http(
                            StatusCode::BAD_REQUEST,
                            format!("unknown perspective {}", world.perspective),
                        )
                    })?;
                    let role = actor_in_world(conn, user.user_id, false, world.world_id).role;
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
                let client: Uuid = diesel::insert_into(assistant_clients::table)
                    .values((
                        assistant_clients::client_id.eq(format!("e2e-{}", Uuid::new_v4())),
                        assistant_clients::client_name.eq(&name),
                        assistant_clients::redirect_uris
                            .eq(vec![Some("http://localhost/e2e".to_owned())]),
                        assistant_clients::registration.eq("dynamic"),
                    ))
                    .returning(assistant_clients::id)
                    .get_result(conn)?;
                let connection_id: Uuid = diesel::insert_into(assistant_connections::table)
                    .values(NewAssistantConnection {
                        user_id: user.user_id,
                        client_id: client,
                        client_name: &name,
                        scopes: scopes.into_iter().map(Some).collect(),
                        created_by: user.user_id,
                        updated_by: user.user_id,
                    })
                    .returning(assistant_connections::id)
                    .get_result(conn)?;
                for (world_id, perspective, actor_id) in worlds {
                    diesel::insert_into(assistant_connection_worlds::table)
                        .values(AssistantConnectionWorld {
                            connection_id,
                            world_id,
                            perspective: perspective.as_str().to_owned(),
                            actor_id: match perspective {
                                Perspective::GameMaster => None,
                                Perspective::Character => actor_id,
                            },
                        })
                        .execute(conn)?;
                }
                let access_token = issue_access_token(conn, connection_id, chrono::Utc::now())?;
                Ok(Json(Minted {
                    access_token,
                    connection_id,
                }))
            })
        })
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "task failed".to_owned()))?
        .map_err(|e| match e {
            MintError::Http(status, text) => (status, text),
            MintError::Db(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        })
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
