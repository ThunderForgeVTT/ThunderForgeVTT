use crate::admin::user_role;
use crate::auth_middleware::AuthenticatedUser;
use crate::models::{User, World, WorldEvent}; // Policy disabled
use crate::schema::{
    login_two_factor_challenges, oauth_link_challenges, user_oauth_accounts, user_sessions, users,
    world_events, worlds,
};
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use base64::{Engine as _, engine::general_purpose};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use tower_cookies::{Cookie, Cookies};
use tracing::info;
use zip::write::SimpleFileOptions;

#[derive(Debug, Clone, Serialize)]
pub struct PublicUser {
    pub id: uuid::Uuid,
    pub username: String,
    pub email: String,
    pub role: String,
    pub is_admin: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Debug, Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
}

mod deletion_pg;
pub mod export_content;
mod export_content_pg;
mod shape_cleanup;

pub(crate) use deletion_pg::delete_user_data_on_pg;

pub use export_content::{
    ExportedAbility, ExportedActor, ExportedCollection, ExportedItem, ExportedLoreEntry,
    ExportedScene, WithheldFromExport,
};

#[derive(Debug, Clone, Serialize)]
pub struct ExportCounts {
    pub worlds: usize,
    pub world_events: usize,
    pub policies: usize,
    pub scenes: usize,
    pub actors: usize,
    pub items: usize,
    pub abilities: usize,
    pub lore_entries: usize,
    pub collections: usize,
    /// Spec 048: characters brought in from sheets, their versions, and the
    /// import records of the characters this person owns.
    pub brought_characters: usize,
    pub sheet_versions: usize,
    pub actor_imports: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportManifest {
    pub schema_version: &'static str,
    pub exported_at: DateTime<Utc>,
    pub counts: ExportCounts,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaceholderDomainExport {
    pub schema_version: &'static str,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserDataExport {
    pub manifest: ExportManifest,
    pub user: PublicUser,
    pub worlds: Vec<World>,
    pub world_events: Vec<WorldEvent>,
    pub policies: Vec<String>, // Policy disabled
    /// Spec 039 T076 (ADR-011 as amended): what the person made, as the
    /// export's own shapes rather than table rows.
    pub scenes: Vec<ExportedScene>,
    pub actors: Vec<ExportedActor>,
    pub items: Vec<ExportedItem>,
    pub abilities: Vec<ExportedAbility>,
    pub lore_entries: Vec<ExportedLoreEntry>,
    pub collections: Vec<ExportedCollection>,
    /// What this person holds that the export does not carry, each with the
    /// reason (spec 049 FR-052, FR-053). Their uploaded books today.
    pub withheld: Vec<WithheldFromExport>,
    /// Spec 048 T083: characters brought in from sheets, each version's
    /// reading, and the files under `sheets/` in the ZIP.
    pub brought_characters: Vec<export_content::ExportedBroughtCharacter>,
    pub actor_imports: Vec<export_content::ExportedActorImport>,
    /// Still reserved: neither is something a person makes.
    pub asset_packs: Vec<PlaceholderDomainExport>,
    pub game_systems: Vec<PlaceholderDomainExport>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct UserDataDeleteSummary {
    pub worlds_deleted: i64,
    pub world_events_deleted: i64,
    pub policies_deleted: i64,
    pub oauth_links_deleted: i64,
    pub sessions_deleted: i64,
    pub login_challenges_deleted: i64,
    pub oauth_link_challenges_deleted: i64,
    pub users_deleted: i64,
    /// Drawings the account made in worlds it did not create (spec 082 R9).
    pub shapes_deleted: i64,
    /// Characters the account brought in, with their sheet versions (spec 048).
    pub brought_characters_deleted: i64,
    /// The kept sheet files, deleted after the transaction commits.
    #[serde(skip)]
    pub sheet_file_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserDataDeleteResponse {
    pub status: &'static str,
    pub message: String,
    pub summary: UserDataDeleteSummary,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/user/data", delete(delete_user_data))
}

/// The download, on a router of its own because it is one of the two things a
/// **disabled** account may still do (spec 039 FR-031). `main.rs` layers it
/// with `require_authenticated_user_even_if_disabled`; everything in
/// [`router`] refuses a disabled account like every other route.
pub fn export_router() -> Router<AppState> {
    Router::new().route("/user/data/export", get(export_user_data))
}

impl From<User> for PublicUser {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            email: user.email,
            role: user_role(user.is_admin).to_string(),
            is_admin: user.is_admin,
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

pub async fn load_public_user(state: &AppState, user_id: uuid::Uuid) -> Result<PublicUser, String> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;

    let user = sqlx::query!(
        "SELECT id, username, email, is_admin, created_at, updated_at FROM users WHERE id = $1",
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| "Failed to load user".to_string())?;
    Ok(PublicUser {
        id: user.id,
        username: user.username,
        email: user.email,
        role: user_role(user.is_admin).to_string(),
        is_admin: user.is_admin,
        created_at: user.created_at,
        updated_at: user.updated_at,
    })
}

pub async fn record_auth_audit_event(
    state: &AppState,
    actor_user_id: Option<uuid::Uuid>,
    event_type: &str,
    subject_user_hash: Option<String>,
    metadata: Option<serde_json::Value>,
) -> Result<(), String> {
    let _ = state;
    info!(
        event_type,
        actor_user_id = actor_user_id.map(|id| id.to_string()),
        subject_user_hash,
        metadata = metadata.map(|value| value.to_string()),
        "auth audit event"
    );
    Ok(())
}

pub fn hash_user_identifier_for_audit(secret: &str, user_id: uuid::Uuid) -> String {
    let digest = Sha256::digest(format!("thunderforge:user:{secret}:{user_id}").as_bytes());
    general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

pub async fn export_user_data_payload(
    state: &AppState,
    user_id: uuid::Uuid,
) -> Result<UserDataExport, String> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;

    let loaded = async {
        let user = sqlx::query_as!(
            User,
            "SELECT id, username, email, is_admin, password_hash, created_at, updated_at,
                    two_factor_enabled, two_factor_secret_encrypted, two_factor_confirmed_at,
                    two_factor_admin_required
             FROM users WHERE id = $1",
            user_id,
        )
        .fetch_one(&mut *conn)
        .await?;

        let owned_worlds = sqlx::query_as!(
            World,
            "SELECT id, name, description, game_system_id, interface_pack_id, created_by,
                    updated_by, created_at, updated_at, session_notes,
                    allow_player_created_actors, genie_resource_carryover_enabled,
                    default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                    allow_player_actor_art, rolls_cleared_at, players_recap,
                    players_recap_updated_at, link_previews
             FROM worlds WHERE created_by = $1
             ORDER BY created_at ASC",
            user_id,
        )
        .fetch_all(&mut *conn)
        .await?;

        let owned_events = sqlx::query_as!(
            WorldEvent,
            "SELECT id, world_id, event_code, token_event, created_at, schema_version,
                    updated_at, created_by, updated_by
             FROM world_events WHERE created_by = $1
             ORDER BY created_at ASC",
            user_id,
        )
        .fetch_all(&mut *conn)
        .await?;

        let owned_policies: Vec<String> = vec![]; // Policies disabled

        let content = export_content_pg::load_content_pg(&mut conn, user_id).await?;

        Ok::<_, sqlx::Error>((user, owned_worlds, owned_events, owned_policies, content))
    }
    .await;
    let (user, owned_worlds, owned_events, owned_policies, content) =
        loaded.map_err(|_| "Failed to query export data".to_string())?;

    Ok(UserDataExport {
        manifest: ExportManifest {
            // v2: the person's own content, as shapes (ADR-011 as amended).
            // v3: without `world_tokens`, whose table was dropped — a scene's
            // tokens were never in it (ADR-040).
            // v4: characters brought in from sheets, and their files in the
            // ZIP under `sheets/` (spec 048).
            schema_version: "v4",
            exported_at: Utc::now(),
            counts: ExportCounts {
                worlds: owned_worlds.len(),
                world_events: owned_events.len(),
                policies: owned_policies.len(),
                scenes: content.scenes.len(),
                actors: content.actors.len(),
                items: content.items.len(),
                abilities: content.abilities.len(),
                lore_entries: content.lore_entries.len(),
                collections: content.collections.len(),
                brought_characters: content.brought_characters.len(),
                sheet_versions: content
                    .brought_characters
                    .iter()
                    .map(|c| c.versions.len())
                    .sum(),
                actor_imports: content.actor_imports.len(),
            },
        },
        user: PublicUser::from(user),
        worlds: owned_worlds,
        world_events: owned_events,
        policies: owned_policies,
        scenes: content.scenes,
        actors: content.actors,
        items: content.items,
        abilities: content.abilities,
        lore_entries: content.lore_entries,
        collections: content.collections,
        withheld: content.withheld,
        brought_characters: content.brought_characters,
        actor_imports: content.actor_imports,
        asset_packs: Vec::new(),
        game_systems: Vec::new(),
    })
}

pub async fn delete_user_data_owned(
    state: &AppState,
    user_id: uuid::Uuid,
) -> Result<UserDataDeleteSummary, String> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;
    let summary = delete_user_data_on_pg(&mut conn, user_id)
        .await
        .map_err(|_| "Failed to delete user data".to_string())?;
    drop(conn);
    // Spec 048 T085: the rows are gone and committed; now the files.
    crate::sheet_import::account::delete_sheet_files(state, &summary.sheet_file_keys).await;
    Ok(summary)
}

async fn export_user_data(
    Extension(auth_user): Extension<AuthenticatedUser>,
    State(state): State<AppState>,
    Query(query): Query<ExportQuery>,
) -> Response {
    let export_format = match normalize_export_format(query.format.as_deref()) {
        Ok(value) => value,
        Err(message) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "status": "invalid_request",
                    "message": message,
                })),
            )
                .into_response();
        }
    };

    let export = match export_user_data_payload(&state, auth_user.user_id).await {
        Ok(value) => value,
        Err(message) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "status": "export_failed",
                    "message": message,
                })),
            )
                .into_response();
        }
    };

    match export_format {
        "json" => match serde_json::to_vec_pretty(&export) {
            Ok(body) => {
                build_download_response(body, "application/json", "thunderforge-user-export.json")
            }
            Err(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "status": "export_failed",
                    "message": "Failed to serialize export payload",
                })),
            )
                .into_response(),
        },
        "zip" => match export_content::sheet_files_of(&state, auth_user.user_id, &export)
            .await
            .and_then(|sheets| build_zip_export(&export, &sheets))
        {
            Ok(body) => {
                build_download_response(body, "application/zip", "thunderforge-user-export.zip")
            }
            Err(message) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "status": "export_failed",
                    "message": message,
                })),
            )
                .into_response(),
        },
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn delete_user_data(
    Extension(auth_user): Extension<AuthenticatedUser>,
    State(state): State<AppState>,
    cookies: Cookies,
) -> (StatusCode, Json<UserDataDeleteResponse>) {
    let user_id = auth_user.user_id;
    let summary = match delete_user_data_owned(&state, user_id).await {
        Ok(summary) => summary,
        Err(message) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(UserDataDeleteResponse {
                    status: "deletion_failed",
                    message,
                    summary: UserDataDeleteSummary::default(),
                }),
            );
        }
    };

    let subject_user_hash = hash_user_identifier_for_audit(&state.config.secret, user_id);
    let _ = record_auth_audit_event(
        &state,
        None,
        "user_data_deleted",
        Some(subject_user_hash.clone()),
        Some(serde_json::json!({
            "worlds_deleted": summary.worlds_deleted,
            "world_events_deleted": summary.world_events_deleted,
            "policies_deleted": summary.policies_deleted,
        })),
    )
    .await;

    cookies
        .private(&state.key)
        .remove(Cookie::new("session", ""));
    cookies.remove(Cookie::new("csrf_token", ""));

    info!(subject_user_hash, "user data permanently deleted");

    (
        StatusCode::OK,
        Json(UserDataDeleteResponse {
            status: "deleted",
            message: "User profile and owned data were permanently deleted".to_string(),
            summary,
        }),
    )
}

/// The deletion itself, on a connection the caller holds — so the termination
/// sweep (spec 039 US7) runs the same code a person deleting their own account
/// does, inside the transaction that closes the window.
pub(crate) fn delete_user_data_on(
    conn: &mut PgConnection,
    user_id: uuid::Uuid,
) -> Result<UserDataDeleteSummary, diesel::result::Error> {
    conn.transaction(|conn| {
        let mut summary = UserDataDeleteSummary::default();

        let owned_world_ids = worlds::table
            .filter(worlds::created_by.eq(user_id))
            .select(worlds::id)
            .load::<uuid::Uuid>(conn)?;

        // Decided 2026-09-08 (spec 039's contract records it): the account's
        // worlds go, including ones other people play in — but every
        // character owned by somebody else is moved to its player first. In
        // this transaction, so a rescue that failed means nothing was deleted.
        crate::collections::rescue::rescue_characters_sync(conn, user_id, &owned_world_ids)?;

        if !owned_world_ids.is_empty() {
            summary.world_events_deleted += diesel::delete(
                world_events::table.filter(world_events::world_id.eq_any(&owned_world_ids)),
            )
            .execute(conn)? as i64;

            summary.worlds_deleted +=
                diesel::delete(worlds::table.filter(worlds::id.eq_any(&owned_world_ids)))
                    .execute(conn)? as i64;
        }

        // Spec 082 R9: their drawings in worlds that remain, before the
        // user row goes, or its foreign keys refuse the deletion.
        summary.shapes_deleted += shape_cleanup::forget_shapes_of(conn, user_id)?;

        // Spec 048 T085: the sheets the account brought go with it; the
        // files are deleted by the caller once this commits.
        let sheets = crate::sheet_import::account::forget_sheets_of_sync(conn, user_id)?;
        summary.brought_characters_deleted += sheets.characters;
        summary.sheet_file_keys = sheets.keys;

        summary.world_events_deleted +=
            diesel::delete(world_events::table.filter(world_events::created_by.eq(user_id)))
                .execute(conn)? as i64;

        //         summary.policies_deleted +=
        //             diesel::delete(policies::table.filter(policies::created_by.eq(user_id)))
        //                 .execute(conn)? as i64;

        summary.oauth_link_challenges_deleted += diesel::delete(
            oauth_link_challenges::table.filter(oauth_link_challenges::user_id.eq(user_id)),
        )
        .execute(conn)? as i64;

        summary.login_challenges_deleted += diesel::delete(
            login_two_factor_challenges::table
                .filter(login_two_factor_challenges::user_id.eq(user_id)),
        )
        .execute(conn)? as i64;

        summary.oauth_links_deleted += diesel::delete(
            user_oauth_accounts::table.filter(user_oauth_accounts::user_id.eq(user_id)),
        )
        .execute(conn)? as i64;

        summary.sessions_deleted +=
            diesel::delete(user_sessions::table.filter(user_sessions::user_id.eq(user_id)))
                .execute(conn)? as i64;

        // Spec 039 FR-010/FR-037: the agreements survive the account, with the
        // name removed. Inside this transaction so the redaction and the
        // deletion are one act — never a deleted account whose name is still
        // on its records, and never a redaction for a deletion that rolled back.
        crate::attestation::redact_for_deleted_account(conn, user_id)?;

        // Spec 039 FR-037: a notice is addressed to a person and says nothing
        // once they are gone, so unlike an agreement it does not survive them.
        // The moderation cases it described are untouched.
        diesel::delete(
            crate::schema::account_notices::table
                .filter(crate::schema::account_notices::account_id.eq(user_id)),
        )
        .execute(conn)?;

        summary.users_deleted +=
            diesel::delete(users::table.filter(users::id.eq(user_id))).execute(conn)? as i64;

        Ok::<UserDataDeleteSummary, diesel::result::Error>(summary)
    })
}

fn normalize_export_format(format: Option<&str>) -> Result<&'static str, &'static str> {
    match format
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "json" => Ok("json"),
        "zip" => Ok("zip"),
        _ => Err("Unsupported export format. Use 'json' or 'zip'."),
    }
}

fn build_zip_export(
    export: &UserDataExport,
    sheets: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    let export_json =
        serde_json::to_vec_pretty(export).map_err(|_| "Failed to serialize export payload")?;
    let manifest_json = serde_json::to_vec_pretty(&export.manifest)
        .map_err(|_| "Failed to serialize export manifest")?;

    let cursor = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(cursor);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    zip.start_file("manifest.json", options)
        .map_err(|e| format!("Failed to create manifest entry: {e}"))?;
    zip.write_all(&manifest_json)
        .map_err(|e| format!("Failed to write manifest entry: {e}"))?;

    zip.start_file("export.json", options)
        .map_err(|e| format!("Failed to create export entry: {e}"))?;
    zip.write_all(&export_json)
        .map_err(|e| format!("Failed to write export entry: {e}"))?;

    // A PDF is compressed already.
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (path, bytes) in sheets {
        zip.start_file(path.as_str(), stored)
            .map_err(|e| format!("Failed to create a sheet entry: {e}"))?;
        zip.write_all(bytes)
            .map_err(|e| format!("Failed to write a sheet entry: {e}"))?;
    }

    zip.finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|e| format!("Failed to finalize zip export: {e}"))
}

fn build_download_response(body: Vec<u8>, content_type: &str, filename: &str) -> Response {
    let mut response = body.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(content_type).expect("valid content type"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            .expect("valid content disposition"),
    );
    response
}

#[cfg(test)]
#[path = "library_deletion_tests.rs"]
mod library_deletion_tests;

#[cfg(test)]
#[path = "shape_cleanup_tests.rs"]
mod shape_cleanup_tests;

#[cfg(test)]
#[path = "sheet_data_tests.rs"]
mod sheet_data_tests;

#[cfg(test)]
mod tests {
    use super::{hash_user_identifier_for_audit, normalize_export_format};

    #[test]
    fn export_format_defaults_to_json() {
        assert_eq!(normalize_export_format(None), Ok("json"));
    }

    #[test]
    fn export_format_rejects_unknown_value() {
        assert_eq!(
            normalize_export_format(Some("tar")),
            Err("Unsupported export format. Use 'json' or 'zip'.")
        );
    }

    #[test]
    fn audit_hash_is_deterministic() {
        let user_id = uuid::Uuid::nil();
        let first = hash_user_identifier_for_audit("test-secret", user_id);
        let second = hash_user_identifier_for_audit("test-secret", user_id);

        assert_eq!(first, second);
        assert!(!first.is_empty());
    }

    /// Spec 039 FR-010/FR-037, through the real deletion path: the account
    /// goes, its agreements stay, and the name is the only thing that leaves
    /// with it.
    ///
    /// `attestation_tests` proves `redact_for_deleted_account` does the right
    /// thing. This proves somebody calls it — remove the redaction from
    /// `delete_user_data_on_pg` and the name survives the account.
    #[tokio::test]
    async fn an_agreement_outlives_the_account_that_made_it() {
        use crate::attestation::{PendingAttestation, PublishableKind, record};
        use crate::test_support::pg::{insert_test_user, test_db};
        use crate::test_support::test_app_state;

        let state = test_app_state();
        crate::legal::ensure_terms_versions_recorded(&state)
            .await
            .expect("archive");
        let version = crate::legal::sharing_terms().version_id;

        let user_id = insert_test_user(&mut test_db());
        let publishable_id = uuid::Uuid::now_v7();
        let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
        record(
            &mut conn,
            &PendingAttestation {
                subject_user_id: user_id,
                subject_username: Some("leaving".to_string()),
                terms_version_id: version.clone(),
                kind: PublishableKind::Item,
                publishable_id,
                world_id: None,
            },
            uuid::Uuid::now_v7(),
        )
        .await
        .expect("record");

        let summary = super::delete_user_data_on_pg(&mut conn, user_id)
            .await
            .expect("delete");
        assert_eq!(summary.users_deleted, 1);

        let still_there = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM users WHERE id = $1"#,
            user_id,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("count");
        assert_eq!(still_there, 0, "the account itself is gone");

        let kept = sqlx::query!(
            "SELECT subject_username, terms_version_id, publishable_id FROM attestations
             WHERE subject_user_id = $1 LIMIT 1",
            user_id,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("the agreement must survive the account that made it");
        assert_eq!(kept.subject_username, None, "and the name must not");
        assert_eq!(kept.terms_version_id, version);
        assert_eq!(kept.publishable_id, Some(publishable_id));
    }

    /// Where each of `player`'s characters now lives: `(actor, world, world name)`.
    async fn characters_of(
        conn: &mut sqlx::PgConnection,
        player: uuid::Uuid,
    ) -> Vec<(uuid::Uuid, uuid::Uuid, String)> {
        let placed = sqlx::query!(
            "SELECT id, world_id FROM world_actors WHERE owned_by = $1",
            player,
        )
        .fetch_all(&mut *conn)
        .await
        .expect("characters");
        let mut out = Vec::new();
        for actor in placed {
            let name = sqlx::query_scalar!(
                "SELECT name FROM worlds WHERE id = $1 LIMIT 1",
                actor.world_id,
            )
            .fetch_one(&mut *conn)
            .await
            .expect("world");
            out.push((actor.id, actor.world_id, name));
        }
        out
    }

    /// Decided 2026-09-08, and spec 039's T068 as amended by it: deleting an
    /// account deletes its worlds — even one somebody else plays in — and
    /// moves each player's character to that player first, filed as a
    /// collection named for the world it came from. The GM's own NPC goes
    /// with the world.
    #[tokio::test]
    async fn a_players_character_outlives_the_world_it_was_played_in() {
        use crate::test_support::pg::{
            insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
        };
        use crate::test_support::test_app_state;

        let state = test_app_state();
        let mut db = test_db();
        let gm = insert_test_user(&mut db);
        let campaign = insert_test_world(&mut db, gm);
        let scene = insert_test_scene(&mut db, campaign, gm);
        let player = insert_test_user(&mut db);
        let character = insert_test_actor(&mut db, campaign, scene, player);
        insert_test_actor(&mut db, campaign, scene, gm);
        let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
        let campaign_name =
            sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1 LIMIT 1", campaign)
                .fetch_one(&mut *conn)
                .await
                .expect("name");

        super::delete_user_data_on_pg(&mut conn, gm)
            .await
            .expect("delete");

        let campaign_left = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM worlds WHERE id = $1"#,
            campaign,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("count");
        assert_eq!(
            campaign_left, 0,
            "the world goes with its creator — decided, not a defect"
        );

        let rescued = characters_of(&mut conn, player).await;
        assert_eq!(
            rescued.len(),
            1,
            "the player's character, and only theirs: {rescued:?}"
        );
        let (copy, home, home_name) = &rescued[0];
        assert_ne!(*copy, character, "a copy, in a world that survives");
        assert!(
            home_name.ends_with("'s characters"),
            "a world of the player's own: {home_name}",
        );

        let filed_under = sqlx::query_scalar!(
            "SELECT c.name FROM world_collection_members m
             INNER JOIN world_collections c ON c.id = m.collection_id
             WHERE m.member_id = $1 AND c.world_id = $2
             LIMIT 1",
            *copy,
            *home,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("filed in a collection");
        assert_eq!(
            filed_under, campaign_name,
            "named for the world it came from"
        );

        let told = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM account_notices
               WHERE account_id = $1 AND kind = $2"#,
            player,
            crate::notices::kind::ACTOR_RESCUED,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("count");
        assert_eq!(told, 1, "and the player is told where it went");
    }

    /// Spec 039 T076: the download carries what the person made — the
    /// character they own (with what it carries), and the items, abilities,
    /// lore and collections they wrote. A download missing them is not the
    /// remedy a disabled account is offered.
    #[tokio::test]
    async fn the_export_carries_everything_a_person_made() {
        use crate::test_support::pg::{
            insert_test_ability, insert_test_actor, insert_test_item, insert_test_lore_entry,
            insert_test_scene, insert_test_user, insert_test_world, test_db,
        };
        use crate::test_support::test_app_state;

        let state = test_app_state();
        let mut db = test_db();
        let author = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, author);
        let scene = insert_test_scene(&mut db, world, author);
        let actor = insert_test_actor(&mut db, world, scene, author);
        let item = insert_test_item(&mut db, world, author);
        let ability = insert_test_ability(&mut db, world, author);
        let lore = insert_test_lore_entry(&mut db, world, author);
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_actor_inventory
                 (id, actor_id, item_id, item_name_snapshot, quantity, created_at, updated_at)
             VALUES ($1, $2, $3, 'Lantern', 2, $4, $4)",
            uuid::Uuid::now_v7(),
            actor,
            Some(item),
            now,
        )
        .execute(&state.pg)
        .await
        .expect("inventory");
        let collection = uuid::Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_collections
                 (id, world_id, name, created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, 'Mine', $3, $3, $4, $4)",
            collection,
            world,
            author,
            now,
        )
        .execute(&state.pg)
        .await
        .expect("collection");

        let export = super::export_user_data_payload(&state, author)
            .await
            .expect("export");

        assert_eq!(export.manifest.schema_version, "v4");
        let exported_actor = export
            .actors
            .iter()
            .find(|a| a.id == actor)
            .expect("the character");
        assert_eq!(
            exported_actor.inventory,
            vec![super::export_content::ExportedInventoryLine {
                name: "Lantern".to_string(),
                quantity: 2,
            }],
            "with what it carries",
        );
        assert!(export.items.iter().any(|i| i.id == item));
        assert!(export.abilities.iter().any(|a| a.id == ability));
        assert!(export.lore_entries.iter().any(|l| l.id == lore));
        assert!(export.collections.iter().any(|c| c.id == collection));
        assert!(export.scenes.iter().any(|s| s.id == scene));
        assert_eq!(export.manifest.counts.actors, export.actors.len());
    }

    /// Spec 049 FR-052, FR-053: a person's uploaded books do not leave in
    /// their export — and are **named** as not leaving, with the reason every
    /// other route gives, so the download is not silently thinner than the
    /// shelf. What they made by hand beside the book still comes along.
    #[tokio::test]
    async fn an_uploaded_book_is_withheld_from_the_export_by_name_and_reason() {
        use crate::compendium::ContentOrigin;
        use crate::compendium::store::{NewBook, import_book};
        use crate::test_support::pg::{
            insert_test_item, insert_test_user, insert_test_world, test_db,
        };
        use crate::test_support::test_app_state;

        let state = test_app_state();
        let mut db = test_db();
        let reader = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, reader);
        let homebrew = insert_test_item(&mut db, world, reader);
        // `import_book` is the content area's, on a Diesel connection.
        let mut conn = crate::test_support::try_test_connection().expect("conn");
        let book = import_book(
            &mut conn,
            reader,
            NewBook {
                book_title: "Monster Manual".to_string(),
                source_hash: format!("{:0>64}", uuid::Uuid::now_v7().simple()),
                system_id: "test-system".to_string(),
                parser_version: "reader-test".to_string(),
                page_count: 1,
                silent_page_count: 0,
            },
            &[crate::content::Entry {
                kind: "prose".to_string(),
                name: "Tarrasque".to_string(),
                name_state: crate::content::NameState::Clear,
                page: 1,
                values: Default::default(),
                text: Some("It does not stop.".to_string()),
                suspect: false,
                extras: None,
            }],
        )
        .expect("import");
        drop(conn);

        let export = super::export_user_data_payload(&state, reader)
            .await
            .expect("export");

        assert!(export.items.iter().any(|i| i.id == homebrew));
        let withheld = export
            .withheld
            .iter()
            .find(|w| w.id == book.id)
            .expect("the book must be named as withheld, not silently absent");
        assert_eq!(withheld.kind, "compendium");
        assert_eq!(withheld.title, "Monster Manual");
        assert_eq!(
            Some(withheld.reason),
            ContentOrigin::Uploaded.refusal_reason(),
            "the export gives the same reason as every other route out"
        );
        let serialised = serde_json::to_string(&export).expect("serialise");
        assert!(
            !serialised.contains("Tarrasque") && !serialised.contains("It does not stop."),
            "nothing of the book's contents travels in the download"
        );
    }

    /// A player who already has a world on the same system gets the character
    /// there, rather than a new world every time a campaign ends.
    #[tokio::test]
    async fn a_rescued_character_goes_to_a_world_the_player_already_has() {
        use crate::test_support::pg::{
            insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
        };
        use crate::test_support::test_app_state;

        let state = test_app_state();
        let mut db = test_db();
        let gm = insert_test_user(&mut db);
        let campaign = insert_test_world(&mut db, gm);
        let scene = insert_test_scene(&mut db, campaign, gm);
        let player = insert_test_user(&mut db);
        let their_own = insert_test_world(&mut db, player);
        insert_test_scene(&mut db, their_own, player);
        insert_test_actor(&mut db, campaign, scene, player);

        let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
        super::delete_user_data_on_pg(&mut conn, gm)
            .await
            .expect("delete");

        let rescued = characters_of(&mut conn, player).await;
        assert_eq!(rescued.len(), 1);
        assert_eq!(
            rescued[0].1, their_own,
            "the world they already had on this system"
        );
    }
}
