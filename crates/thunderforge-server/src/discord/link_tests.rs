//! Spec 123 US6 (T015): linking a Discord account. Discord is a local
//! stand-in serving the token and identity endpoints; no real secret.

use axum::Router;
use axum::routing::{get, post};
use serde_json::json;
use thunderforge_discord_protocol::RefusalReason;
use uuid::Uuid;

use super::fixtures::{ask_in_discord, gm_world, link, snowflake, user, with_feature};
use super::link::{
    DiscordApi, DiscordClient, DiscordIdentity, LinkRefused, Linked, authorize_url, begin,
    complete, consume, identity_from_me, link_from_sign_in, store, unlink,
};
use crate::test_support::{own_connection, test_app_state};

/// A stand-in for Discord's OAuth that vouches for `id` named `name`.
async fn discord_vouching_for(id: &str, name: &str) -> DiscordApi {
    let me = json!({"id": id, "username": "mira", "global_name": name});
    let app = Router::new()
        .route(
            "/oauth2/token",
            post(|| async { axum::Json(json!({"access_token": "a", "token_type": "Bearer"})) }),
        )
        .route("/users/@me", get(move || async move { axum::Json(me) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    DiscordApi::at(&format!("http://{addr}"))
}

fn client() -> DiscordClient {
    DiscordClient {
        client_id: "123456789012345678".to_owned(),
        client_secret: "not-a-secret".to_owned(),
    }
}

async fn linked_as(user_id: Uuid) -> Option<(String, String)> {
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "SELECT discord_user_id, display_name FROM discord_links WHERE user_id = $1",
        user_id
    )
    .fetch_optional(&mut *conn)
    .await
    .unwrap()
    .map(|r| (r.discord_user_id, r.display_name))
}

async fn begun(user_id: Uuid) -> String {
    let mut conn = own_connection().await.unwrap();
    begin(
        &mut conn,
        user_id,
        "http://localhost/api/authentication/discord/link/callback",
    )
    .await
    .unwrap()
    .0
}

/// US6 scenario 1: through Discord's consent screen, asking `identify`
/// only; the link keeps the account's id and name.
#[tokio::test]
async fn linking_proves_the_account_through_discord_and_keeps_its_name() {
    let person = user();
    let discord = snowflake();
    let api = discord_vouching_for(&discord, "Mira the Bold").await;
    let state_token = begun(person).await;

    let url = authorize_url(&api, "123456789012345678", "http://x/cb", &state_token, "v").unwrap();
    assert!(url.contains("scope=identify"), "{url}");
    assert!(!url.contains("bot"), "a link asks for no bot: {url}");
    assert!(url.contains(&format!("state={state_token}")), "{url}");

    let state = test_app_state();
    assert_eq!(
        complete(&state, &api, &client(), person, &state_token, "code").await,
        Ok(Linked::Linked)
    );
    assert_eq!(
        linked_as(person).await,
        Some((discord, "Mira the Bold".to_owned()))
    );

    // The state is single use.
    assert_eq!(
        complete(&state, &api, &client(), person, &state_token, "code").await,
        Err(LinkRefused::NotValid)
    );
}

/// A return that is not the person's who began it links nothing.
#[tokio::test]
async fn a_link_begun_by_someone_else_is_refused() {
    let (alice, mallory) = (user(), user());
    let state_token = begun(alice).await;
    let mut conn = own_connection().await.unwrap();
    assert_eq!(
        consume(&mut conn, &state_token, mallory).await,
        Err(LinkRefused::NotYours)
    );
    assert_eq!(
        consume(&mut conn, "not-a-state", alice).await,
        Err(LinkRefused::NotValid)
    );
}

/// US6 scenario 2: one Discord account belongs to one ThunderForge account.
#[tokio::test]
async fn a_discord_account_linked_to_someone_else_is_refused() {
    let (first, second) = (user(), user());
    let discord = link(first).await;
    let identity = DiscordIdentity {
        id: discord.clone(),
        display_name: "Mira".to_owned(),
    };
    let mut conn = own_connection().await.unwrap();
    assert_eq!(
        store(&mut conn, second, &identity).await,
        Err(LinkRefused::Taken)
    );
    assert_eq!(LinkRefused::Taken.word(), "taken");
    assert_eq!(linked_as(second).await, None);
    assert_eq!(
        store(&mut conn, first, &identity).await,
        Ok(Linked::AlreadyTheirs)
    );
}

/// US6 scenario 3: unlinked, the companion stops acting for them at once;
/// nothing they did is undone.
#[tokio::test]
async fn after_unlinking_the_companion_no_longer_acts_for_them() {
    let (gm, _world) = gm_world();
    let discord = link(gm).await;
    let (guild, channel) = (snowflake(), snowflake());
    let mut conn = own_connection().await.unwrap();
    assert!(unlink(&mut conn, gm).await.unwrap());
    assert!(
        !unlink(&mut conn, gm).await.unwrap(),
        "nothing left to unlink"
    );
    drop(conn);

    let outcome = ask_in_discord(
        "register",
        &discord,
        &guild,
        &channel,
        json!({"world": "anything"}),
    )
    .await;
    assert_eq!(outcome.reason, Some(RefusalReason::NotLinked));
}

/// US6 scenario 4: deleting the account deletes the link.
#[tokio::test]
async fn deleting_the_account_deletes_the_link() {
    let person = user();
    link(person).await;
    crate::users::delete_user_data_owned(&test_app_state(), person)
        .await
        .unwrap();
    assert_eq!(linked_as(person).await, None);
}

/// FR-022: signing in with Discord links it, unless either side is linked.
#[tokio::test]
async fn signing_in_with_discord_links_it_unless_either_side_is_taken() {
    let (person, other) = (user(), user());
    let discord = snowflake();
    let identity = DiscordIdentity {
        id: discord.clone(),
        display_name: "Mira".to_owned(),
    };
    let mut conn = own_connection().await.unwrap();
    assert!(
        link_from_sign_in(&mut conn, person, &identity)
            .await
            .unwrap()
    );
    assert!(
        !link_from_sign_in(&mut conn, other, &identity)
            .await
            .unwrap()
    );
    drop(conn);
    assert_eq!(linked_as(person).await.map(|l| l.0), Some(discord));
    assert_eq!(linked_as(other).await, None);
}

#[test]
fn the_name_is_the_display_name_else_the_username() {
    let named = identity_from_me(&json!({"id": "1", "username": "u", "global_name": "G"}));
    assert_eq!(named.unwrap().display_name, "G");
    let plain = identity_from_me(&json!({"id": "1", "username": "u", "global_name": null}));
    assert_eq!(plain.unwrap().display_name, "u");
    assert_eq!(identity_from_me(&json!({"username": "u"})), None);
}

/// FR-001: with the feature off, there is no link to see or remove.
#[test]
fn the_link_is_not_offered_while_the_feature_is_off() {
    with_feature(false, || async {
        let state = test_app_state();
        let person = user();
        let refused = super::graphql::my_link(&state, person).await.unwrap_err();
        assert_eq!(code(&refused), Some("FEATURE_OFF".to_owned()));
        let refused = super::graphql::unlink(&state, person).await.unwrap_err();
        assert_eq!(code(&refused), Some("FEATURE_OFF".to_owned()));
    });
}

/// The person's link as the account's Connections page reads it.
#[test]
fn the_page_shows_the_discord_name_and_when_it_was_linked() {
    with_feature(true, || async {
        let state = test_app_state();
        let person = user();
        assert_eq!(super::graphql::my_link(&state, person).await.unwrap(), None);
        let discord = link(person).await;
        let shown = super::graphql::my_link(&state, person)
            .await
            .unwrap()
            .expect("linked");
        assert_eq!(shown.discord_user_id, discord);
        assert_eq!(shown.display_name, "Mira");
        assert!(super::graphql::unlink(&state, person).await.unwrap());
    });
}

pub(super) fn code(error: &async_graphql::Error) -> Option<String> {
    error
        .extensions
        .as_ref()
        .and_then(|e| e.get("code"))
        .and_then(|v| match v {
            async_graphql::Value::String(s) => Some(s.clone()),
            async_graphql::Value::Enum(e) => Some(e.to_string()),
            _ => None,
        })
}
