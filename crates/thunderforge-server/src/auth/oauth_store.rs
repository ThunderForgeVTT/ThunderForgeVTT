//! The database half of the OAuth sign-in flow in `oauth.rs`: reading
//! providers, consuming authorization sessions, resolving an identity to an
//! account, and confirming a link. Split out so `oauth.rs` stays under the
//! 1000-line gate.

use super::*;

/// The enabled provider called `provider_key`, if there is one.
pub(super) async fn enabled_provider_by_key(
    conn: &mut sqlx::PgConnection,
    provider_key: &str,
) -> Result<Option<OAuthProvider>, sqlx::Error> {
    sqlx::query_as!(
        OAuthProvider,
        r#"SELECT id, provider_key, display_name, authorization_url, token_url, userinfo_url,
                  scopes AS "scopes: Vec<Option<String>>", oauth_client_id,
                  oauth_client_secret, configured, enabled, created_at, updated_at,
                  config_source, issuer_url, admits_new_users
           FROM oauth_providers
           WHERE provider_key = $1 AND enabled = true LIMIT 1"#,
        provider_key,
    )
    .fetch_optional(&mut *conn)
    .await
}

/// What [`resolve_identity`] needs from the request, already normalised.
pub(super) struct ResolveIdentity<'a> {
    pub(super) provider_key: &'a str,
    pub(super) provider_user_id: String,
    pub(super) provider_email: Option<String>,
    pub(super) access_token_encrypted: Option<String>,
    pub(super) refresh_token_encrypted: Option<String>,
    pub(super) token_expires_at: Option<chrono::NaiveDateTime>,
    pub(super) now: chrono::NaiveDateTime,
    pub(super) invitation: Option<(uuid::Uuid, &'a AdmissionRoute)>,
    pub(super) admitted_by_provider: Option<&'a AdmissionRoute>,
}

/// What an external identity means here: an existing link, a new account, or
/// a password challenge to link to the account that holds its email.
pub(super) async fn resolve_identity(
    conn: &mut sqlx::PgConnection,
    request: ResolveIdentity<'_>,
) -> Result<ResolveOutcome, sqlx::Error> {
    let ResolveIdentity {
        provider_key,
        provider_user_id,
        provider_email,
        access_token_encrypted,
        refresh_token_encrypted,
        token_expires_at,
        now,
        invitation,
        admitted_by_provider,
    } = request;

    let Some(provider) = enabled_provider_by_key(&mut *conn, provider_key).await? else {
        return Ok(ResolveOutcome::ProviderNotFound);
    };

    let existing_link = sqlx::query!(
        "SELECT id, user_id FROM user_oauth_accounts
         WHERE provider_id = $1 AND provider_user_id = $2 LIMIT 1",
        provider.id,
        provider_user_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(existing_link) = existing_link {
        let (link_id, link_user_id) = (existing_link.id, existing_link.user_id);
        sqlx::query!(
            "UPDATE user_oauth_accounts
             SET provider_email = $2, access_token_encrypted = $3,
                 refresh_token_encrypted = $4, token_expires_at = $5, updated_at = $6
             WHERE id = $1",
            link_id,
            provider_email,
            access_token_encrypted,
            refresh_token_encrypted,
            token_expires_at,
            now,
        )
        .execute(&mut *conn)
        .await?;

        return Ok(ResolveOutcome::LinkedUser(link_user_id));
    }

    let Some(provider_email) = provider_email else {
        return Ok(ResolveOutcome::NoMatchingUser);
    };

    let existing_user_id = sqlx::query_scalar!(
        "SELECT id FROM users WHERE email = $1 LIMIT 1",
        provider_email
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(existing_user_id) = existing_user_id else {
        // ADR-042: unlike an existing local account (which still requires
        // password confirmation below before linking), a first-time OAuth
        // identity with no local account at all is auto-provisioned. The
        // provider already vouched for this email, so there is no password
        // to protect and no ambiguity about which account to link.
        let username = unique_username_from_email(&mut *conn, &provider_email).await?;
        // Spec 127 US2: a hashing failure is this sign-in's error, not a panic.
        let random_password_hash =
            crate::auth::sessions::hash_password_off_thread(random_urlsafe(48))
                .await
                .map_err(|e| {
                    sqlx::Error::Protocol(format!(
                        "could not hash the random password for an auto-provisioned account: {e}"
                    ))
                })?;

        let new_user_id = uuid::Uuid::now_v7();
        let link = NewUserOAuthAccount {
            id: uuid::Uuid::now_v7(),
            user_id: new_user_id,
            provider_id: provider.id,
            provider_user_id,
            provider_email: Some(provider_email.clone()),
            access_token_encrypted,
            refresh_token_encrypted,
            token_expires_at,
            linked_at: now,
            created_at: now,
            updated_at: now,
        };
        if !super::account_creation::provision_oauth_account(
            &mut *conn,
            &username,
            &provider_email,
            random_password_hash,
            &link,
            invitation,
            admitted_by_provider,
        )
        .await?
        {
            return Ok(ResolveOutcome::NotAdmitted(
                "This invitation is no longer valid".to_string(),
            ));
        }

        return Ok(ResolveOutcome::ProvisionedUser(new_user_id));
    };

    let challenge_id = uuid::Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO oauth_link_challenges
             (id, user_id, provider_id, provider_user_id, provider_email, challenge_code,
              expires_at, consumed_at, pending_access_token_encrypted,
              pending_refresh_token_encrypted, pending_token_expires_at, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, $8, $9, $10, $11)",
        challenge_id,
        existing_user_id,
        provider.id,
        provider_user_id,
        Some(provider_email),
        uuid::Uuid::now_v7().to_string(),
        now + chrono::Duration::minutes(10),
        access_token_encrypted,
        refresh_token_encrypted,
        token_expires_at,
        now,
    )
    .execute(&mut *conn)
    .await?;

    Ok(ResolveOutcome::PasswordRequired(challenge_id))
}

/// Checks a link challenge and the account's password, and links the
/// identity when both hold.
pub(super) async fn confirm_link(
    conn: &mut sqlx::PgConnection,
    request: &OAuthLinkConfirmRequest,
    now: chrono::NaiveDateTime,
) -> Result<LinkConfirmOutcome, sqlx::Error> {
    let challenge = sqlx::query_as!(
        OAuthLinkChallenge,
        "SELECT id, user_id, provider_id, provider_user_id, provider_email, challenge_code,
                expires_at, consumed_at, pending_access_token_encrypted,
                pending_refresh_token_encrypted, pending_token_expires_at, created_at
         FROM oauth_link_challenges WHERE id = $1",
        request.challenge_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(challenge) = challenge else {
        return Ok(LinkConfirmOutcome::ChallengeInvalid);
    };

    if challenge.consumed_at.is_some() {
        return Ok(LinkConfirmOutcome::ChallengeInvalid);
    }

    if challenge.expires_at <= now {
        return Ok(LinkConfirmOutcome::ChallengeExpired);
    }

    let password_hash = sqlx::query_scalar!(
        "SELECT password_hash FROM users WHERE id = $1",
        challenge.user_id
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(password_hash) = password_hash else {
        return Ok(LinkConfirmOutcome::ChallengeInvalid);
    };

    if !crate::auth::sessions::verify_password_off_thread(
        request.password.clone(),
        password_hash.clone(),
    )
    .await
    {
        return Ok(LinkConfirmOutcome::PasswordMismatch);
    }

    let account_for_subject = sqlx::query_scalar!(
        "SELECT user_id FROM user_oauth_accounts
         WHERE provider_id = $1 AND provider_user_id = $2 LIMIT 1",
        challenge.provider_id,
        challenge.provider_user_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(subject_user_id) = account_for_subject
        && subject_user_id != challenge.user_id
    {
        return Ok(LinkConfirmOutcome::LinkConflict);
    }

    let account_for_user_provider = sqlx::query_scalar!(
        "SELECT id FROM user_oauth_accounts
         WHERE user_id = $1 AND provider_id = $2 LIMIT 1",
        challenge.user_id,
        challenge.provider_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    if account_for_user_provider.is_none() && account_for_subject.is_none() {
        sqlx::query!(
            "INSERT INTO user_oauth_accounts
                 (id, user_id, provider_id, provider_user_id, provider_email,
                  access_token_encrypted, refresh_token_encrypted, token_expires_at,
                  linked_at, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $9)",
            uuid::Uuid::now_v7(),
            challenge.user_id,
            challenge.provider_id,
            challenge.provider_user_id,
            challenge.provider_email,
            challenge.pending_access_token_encrypted,
            challenge.pending_refresh_token_encrypted,
            challenge.pending_token_expires_at,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    sqlx::query!(
        "UPDATE oauth_link_challenges SET consumed_at = $2 WHERE id = $1",
        challenge.id,
        now,
    )
    .execute(&mut *conn)
    .await?;

    Ok(LinkConfirmOutcome::Linked(challenge.user_id))
}

/// The unconsumed, unexpired authorization session for this state, with its
/// enabled and configured provider, marked consumed.
pub(super) async fn consume_authorization_session(
    conn: &mut sqlx::PgConnection,
    provider_key: &str,
    state_token: &str,
    now: chrono::NaiveDateTime,
) -> Result<Option<OAuthAuthorizationContext>, sqlx::Error> {
    let session = sqlx::query_as!(
        OAuthAuthorizationSession,
        "SELECT id, provider_id, oauth_provider_key, oauth_client_id, state, code_verifier,
                redirect_uri, return_to, invitation_code, expires_at, consumed_at, created_at
         FROM oauth_authorization_sessions
         WHERE oauth_provider_key = $1 AND state = $2 LIMIT 1",
        provider_key,
        state_token,
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(session) = session else {
        return Ok(None);
    };

    if session.consumed_at.is_some() || session.expires_at <= now {
        return Ok(None);
    }

    let provider = sqlx::query_as!(
        OAuthProvider,
        r#"SELECT id, provider_key, display_name, authorization_url, token_url, userinfo_url,
                  scopes AS "scopes: Vec<Option<String>>", oauth_client_id,
                  oauth_client_secret, configured, enabled, created_at, updated_at,
                  config_source, issuer_url, admits_new_users
           FROM oauth_providers
           WHERE id = $1 AND enabled = true AND configured = true LIMIT 1"#,
        session.provider_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(provider) = provider else {
        return Ok(None);
    };

    sqlx::query!(
        "UPDATE oauth_authorization_sessions SET consumed_at = $2 WHERE id = $1",
        session.id,
        now,
    )
    .execute(&mut *conn)
    .await?;

    Ok(Some(OAuthAuthorizationContext { provider, session }))
}
