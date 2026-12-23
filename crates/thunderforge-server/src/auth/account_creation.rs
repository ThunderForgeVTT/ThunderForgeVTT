//! The two places a user account row is written outside first-run setup:
//! the local signup form and OAuth auto-provisioning (ADR-042, ADR-072).
//!
//! Both claim the invitation use that admitted the account in the same
//! transaction as the account insert (FR-016, FR-018, SC-006). Admission was
//! judged earlier, read-only, by
//! [`super::registration::ensure_admission_allowed`]; nothing is burned until
//! an account exists, and an account never exists without the use that
//! admitted it. Owner's rule, 2026-10-09: bots, repeated clicks, refreshes,
//! and failed or abandoned signups never burn a use.

use super::*;
use crate::models::NewUserOAuthAccount;
use sqlx::Connection as _;

/// Validates a registration and creates the account, or says why not.
///
/// When admission rested on an invitation, its use is claimed and the
/// redemption recorded in the same transaction as the account insert (FR-016,
/// FR-018, SC-006). A vtt-dev invitation once read 7 of 7 used with three
/// accounts behind it, because the use was taken before validation and only
/// some refusals gave it back; now nothing is taken until the account exists.
pub(super) async fn create_local_account(
    state: &AppState,
    request: &RegisterRequest,
    invitation_id: Option<uuid::Uuid>,
    route: &AdmissionRoute,
) -> Result<uuid::Uuid, Box<(StatusCode, Json<AuthSessionResponse>)>> {
    let username = request.username.trim().to_string();
    let email = request.email.trim().to_lowercase();

    validate_registration_input(&username, &email, &request.password).map_err(|message| {
        auth_session_error(StatusCode::BAD_REQUEST, "invalid_request", message.as_str())
    })?;

    let password_hash = crate::auth::sessions::hash_password_off_thread(request.password.clone())
        .await
        .map_err(|message| {
            auth_session_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "password_hash_failed",
                message.as_str(),
            )
        })?;

    let registration_failed = || {
        auth_session_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "registration_failed",
            "Failed to create account",
        )
    };

    let now = Utc::now().naive_utc();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| registration_failed())?;
    let create_result = write_local_account(
        &mut conn,
        &username,
        &email,
        &password_hash,
        now,
        invitation_id,
        route,
    )
    .await;
    // Back to the pool before a refusal is recorded, which takes its own:
    // holding this one meanwhile waits on itself under load (spec 109 T043).
    drop(conn);

    let refusal = match create_result {
        Ok(value) => return Ok(value),
        Err(RegisterUserError::UsernameTaken) => auth_session_error(
            StatusCode::CONFLICT,
            "username_taken",
            "Username is already in use",
        ),
        Err(RegisterUserError::EmailTaken) => auth_session_error(
            StatusCode::CONFLICT,
            "email_taken",
            "Email is already in use",
        ),
        Err(RegisterUserError::InvitationUnusable) => {
            record_refusal(state, &AdmissionRoute::Local).await;
            auth_session_error(
                StatusCode::CONFLICT,
                "invitation_unusable",
                "This invitation is no longer valid",
            )
        }
        Err(RegisterUserError::Storage) => registration_failed(),
    };
    Err(Box::new(refusal))
}

/// The local signup transaction: uniqueness probes, the account insert, and
/// the invitation claim, together or not at all.
async fn write_local_account(
    conn: &mut sqlx::PgConnection,
    username: &str,
    email: &str,
    password_hash: &str,
    now: chrono::NaiveDateTime,
    invitation_id: Option<uuid::Uuid>,
    route: &AdmissionRoute,
) -> Result<uuid::Uuid, RegisterUserError> {
    let mut tx = conn.begin().await?;

    let username_exists =
        sqlx::query_scalar!("SELECT id FROM users WHERE username = $1 LIMIT 1", username)
            .fetch_optional(&mut *tx)
            .await?;
    if username_exists.is_some() {
        return Err(RegisterUserError::UsernameTaken);
    }

    let email_exists = sqlx::query_scalar!("SELECT id FROM users WHERE email = $1 LIMIT 1", email)
        .fetch_optional(&mut *tx)
        .await?;
    if email_exists.is_some() {
        return Err(RegisterUserError::EmailTaken);
    }

    let user_id = uuid::Uuid::now_v7();
    insert_account(&mut tx, user_id, username, email, password_hash, now).await?;

    // The use is burned here, with the account, or not at all.
    if let Some(invitation_id) = invitation_id {
        let redeemed = crate::auth::instance_access::redeem_for_account_sync_pg(
            &mut tx,
            invitation_id,
            user_id,
            route,
        )
        .await?;
        if !redeemed {
            // Returning before the commit rolls the account insert back.
            return Err(RegisterUserError::InvitationUnusable);
        }
    }

    tx.commit().await?;
    Ok(user_id)
}

/// The `users` row both signup paths write: no admin, no second factor.
async fn insert_account(
    conn: &mut sqlx::PgConnection,
    user_id: uuid::Uuid,
    username: &str,
    email: &str,
    password_hash: &str,
    now: chrono::NaiveDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO users
             (id, username, email, is_admin, password_hash, created_at, updated_at,
              two_factor_enabled, two_factor_secret_encrypted, two_factor_confirmed_at,
              two_factor_admin_required)
         VALUES ($1, $2, $3, false, $4, $5, $5, false, NULL, NULL, false)",
        user_id,
        username,
        email,
        password_hash,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Writes an auto-provisioned OAuth account and its identity link in one
/// transaction, claiming the invitation use with them when admission rested
/// on one.
///
/// Returns `Ok(false)` when the invitation was usable at the gate and is not
/// now (its last use went to a concurrent signup, or it was revoked or
/// expired in between). Everything is rolled back and the caller refuses as
/// for an exhausted invitation. Before this, the use was taken ahead of the
/// inserts and the two inserts ran without a transaction, so a failed link
/// insert left an account no one could sign in to.
pub(super) async fn provision_oauth_account(
    conn: &mut sqlx::PgConnection,
    username: &str,
    email: &str,
    password_hash: String,
    link: &NewUserOAuthAccount,
    invitation: Option<(uuid::Uuid, &AdmissionRoute)>,
    admitted_by_provider: Option<&AdmissionRoute>,
) -> Result<bool, sqlx::Error> {
    let now = link.created_at;
    let mut tx = conn.begin().await?;

    insert_account(&mut tx, link.user_id, username, email, &password_hash, now).await?;

    sqlx::query!(
        "INSERT INTO user_oauth_accounts
             (id, user_id, provider_id, provider_user_id, provider_email,
              access_token_encrypted, refresh_token_encrypted, token_expires_at,
              linked_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        link.id,
        link.user_id,
        link.provider_id,
        link.provider_user_id,
        link.provider_email,
        link.access_token_encrypted,
        link.refresh_token_encrypted,
        link.token_expires_at,
        link.linked_at,
        link.created_at,
        link.updated_at,
    )
    .execute(&mut *tx)
    .await?;

    if let Some((invitation_id, route)) = invitation
        && !crate::auth::instance_access::redeem_for_account_sync_pg(
            &mut tx,
            invitation_id,
            link.user_id,
            route,
        )
        .await?
    {
        // Dropping the transaction uncommitted rolls everything back.
        return Ok(false);
    }
    if let Some(route) = admitted_by_provider {
        crate::auth::instance_access::record_provider_admission_sync_pg(
            &mut tx,
            link.user_id,
            route,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}
