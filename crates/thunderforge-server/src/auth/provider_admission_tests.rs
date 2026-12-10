//! A trusted OAuth provider admits new accounts under `invite_only`
//! (`oauth_providers.admits_new_users`), and nothing else changes.
//!
//! The parent module's `arrange` serialises these tests with the rest of the
//! policy tests, because the policy is one global row.

use super::*;

/// One first-time sign-in through `provider_key`, with no invitation. Returns
/// the status and the email the identity carried.
async fn first_sign_in(
    state: &crate::state::AppState,
    provider_key: &str,
    invitation_code: Option<String>,
) -> (axum::http::StatusCode, String) {
    let suffix = Uuid::now_v7().simple().to_string()[20..].to_string();
    let email = format!("{suffix}@example.test");
    let (status, _) = super::super::super::oauth::resolve_oauth_login(
        state.clone(),
        tower_cookies::Cookies::default(),
        super::super::super::ClientDescription::unknown(),
        super::super::super::OAuthResolveRequest {
            invitation_code,
            sign_in_only: false,
            provider_key: provider_key.to_string(),
            provider_user_id: suffix,
            provider_email: Some(email.clone()),
            access_token: None,
            refresh_token: None,
            token_expires_at: None,
        },
    )
    .await;
    (status, email)
}

/// The `admitted_by_provider` rows naming `user_id`, as (route, policy).
fn provider_admissions_of(state: &crate::state::AppState, user_id: Uuid) -> Vec<(String, String)> {
    use crate::schema::instance_access_events as ev;
    let mut conn = state.db_pool.get().unwrap();
    ev::table
        .filter(ev::event_type.eq("admitted_by_provider"))
        .filter(ev::actor_user_id.eq(user_id))
        .select((ev::attempted_route, ev::policy_at_attempt))
        .load::<(Option<String>, Option<String>)>(&mut conn)
        .unwrap()
        .into_iter()
        .map(|(r, p)| (r.unwrap_or_default(), p.unwrap_or_default()))
        .collect()
}

/// The point of the feature: under `invite_only`, a first sign-in through a
/// trusted provider makes an account with no code, and the log says how.
#[tokio::test]
async fn a_trusted_provider_admits_a_new_account_without_a_code() {
    let (_policy, state, _admin) = arrange("invite_only").await;
    let trusted = insert_test_provider_admitting(&state, true);
    let route = AdmissionRoute::OAuth(trusted.clone());

    assert!(
        matches!(
            ensure_admission_allowed(&state, &route, None).await,
            Ok(Admission::AllowedByProvider)
        ),
        "the gate admits a trusted provider's route with no invitation"
    );

    let (status, email) = first_sign_in(&state, &trusted, None).await;
    let user_id = user_with_email(&state, &email)
        .unwrap_or_else(|| panic!("a trusted provider's first sign-in ({status}) made no account"));
    assert_eq!(
        provider_admissions_of(&state, user_id),
        vec![(format!("oauth:{trusted}"), "invite_only".to_string())],
        "the admission is recorded once, naming the provider and the policy"
    );
}

/// Trust in a provider opens nothing else: password registration and an
/// untrusted provider still need a code under `invite_only`.
#[tokio::test]
async fn invite_only_still_refuses_password_signup_and_untrusted_providers() {
    let (_policy, state, _admin) = arrange("invite_only").await;
    // A trusted provider existing must not leak into the other routes.
    let _trusted = insert_test_provider_admitting(&state, true);
    let untrusted = insert_test_provider(&state);

    assert!(
        matches!(
            ensure_admission_allowed(&state, &AdmissionRoute::Local, None).await,
            Err(AdmissionRefused::Policy(_))
        ),
        "password registration without a code is still refused"
    );
    assert!(
        matches!(
            ensure_admission_allowed(&state, &AdmissionRoute::OAuth(untrusted.clone()), None).await,
            Err(AdmissionRefused::Policy(_))
        ),
        "an untrusted provider still needs a code"
    );

    let (status, email) = first_sign_in(&state, &untrusted, None).await;
    assert_eq!(status, axum::http::StatusCode::CONFLICT);
    assert!(
        user_with_email(&state, &email).is_none(),
        "a refused sign-in leaves no account"
    );
}

/// FR-001: `closed` admits nobody, a trusted provider included.
#[tokio::test]
async fn closed_refuses_even_a_trusted_provider() {
    let (_policy, state, _admin) = arrange("closed").await;
    let trusted = insert_test_provider_admitting(&state, true);

    assert!(matches!(
        ensure_admission_allowed(&state, &AdmissionRoute::OAuth(trusted.clone()), None).await,
        Err(AdmissionRefused::Policy(_))
    ));
    let (status, email) = first_sign_in(&state, &trusted, None).await;
    assert_eq!(status, axum::http::StatusCode::CONFLICT);
    assert!(user_with_email(&state, &email).is_none());
}

/// A disabled provider is trusted with nothing, whatever its flag says.
#[tokio::test]
async fn a_disabled_trusted_provider_admits_nobody() {
    let (_policy, state, _admin) = arrange("invite_only").await;
    let trusted = insert_test_provider_admitting(&state, true);
    {
        use crate::schema::oauth_providers as op;
        let mut conn = state.db_pool.get().unwrap();
        diesel::update(op::table.filter(op::provider_key.eq(&trusted)))
            .set(op::enabled.eq(false))
            .execute(&mut conn)
            .unwrap();
    }
    assert!(matches!(
        ensure_admission_allowed(&state, &AdmissionRoute::OAuth(trusted), None).await,
        Err(AdmissionRefused::Policy(_))
    ));
}

/// An invitation presented through a trusted provider is still redeemed, so
/// the redemption list stays true; a stale one does not lock the person out.
#[tokio::test]
async fn a_trusted_provider_still_honours_and_outlasts_an_invitation() {
    let (_policy, state, admin_id) = arrange("invite_only").await;
    let trusted = insert_test_provider_admitting(&state, true);
    let route = AdmissionRoute::OAuth(trusted.clone());

    let (id, code) = {
        let mut conn = state.db_pool.get().unwrap();
        insert_test_instance_invitation(&mut conn, admin_id, 1, None, false)
    };
    assert!(
        matches!(
            ensure_admission_allowed(&state, &route, Some(&code)).await,
            Ok(Admission::AllowedByInvitation(found)) if found == id
        ),
        "a usable code is redeemed, not bypassed"
    );

    let revoked = {
        let mut conn = state.db_pool.get().unwrap();
        insert_test_instance_invitation(&mut conn, admin_id, 1, None, true).1
    };
    assert!(
        matches!(
            ensure_admission_allowed(&state, &route, Some(&revoked)).await,
            Ok(Admission::AllowedByProvider)
        ),
        "a revoked code does not refuse someone the provider let through"
    );
    assert!(
        matches!(
            ensure_admission_allowed(&state, &AdmissionRoute::Local, Some(&revoked)).await,
            Err(AdmissionRefused::InvitationUnusable)
        ),
        "the same revoked code still refuses password registration"
    );
}
