//! Spec 125's server tests (contracts/sharing-paths.md): sharing a
//! generator, the claim rows (the only widened reach), and the share's
//! rules. Built on spec 112's test helpers.

use axum::http::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::image_generation::jobs;
use crate::image_generation::tests::{
    Table, call, code, connected_key, on, person, portrait, put_picture, table, with,
};
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};

/// The flag for sharing joins spec 112's.
pub(crate) fn sharing_on() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = on();
    vars.push(("THUNDERFORGE_FEATURE_CONNECTION_SHARING", Some("true")));
    vars
}

pub(crate) fn someone(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "Player".into(),
        disabled: false,
    }
}

/// Runs a GraphQL document as `user`, through the app's schema.
pub(crate) async fn gql(state: &AppState, user: Uuid, query: &str) -> async_graphql::Response {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .data(crate::image_generation::provenance::loader(state.clone()))
    .finish()
    .execute(async_graphql::Request::new(query).data(someone(user)))
    .await
}

/// The data of a response that must have succeeded.
pub(crate) fn data(response: async_graphql::Response) -> Value {
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap()
}

/// A refusal's words and code, with `id` written as `<id>`.
pub(crate) fn answer(response: &async_graphql::Response, id: Uuid) -> (String, String) {
    let e = response.errors.first().expect("refused");
    let code = e
        .extensions
        .as_ref()
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string())
        .unwrap_or_default();
    (e.message.replace(&id.to_string(), "<id>"), code)
}

pub(crate) fn error_code(response: &async_graphql::Response) -> String {
    response
        .errors
        .first()
        .and_then(|e| e.extensions.as_ref())
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string().trim_matches('"').to_owned())
        .unwrap_or_default()
}

pub(crate) async fn refusals(state: &AppState, user: Uuid) -> Vec<String> {
    sqlx::query_scalar!(
        "SELECT path FROM connection_refusals WHERE user_id = $1 ORDER BY id",
        user
    )
    .fetch_all(&state.pg)
    .await
    .unwrap()
}

/// `user` claims `actor` in `world` (and may change its pictures).
pub(crate) async fn claim(state: &AppState, world: Uuid, user: Uuid, actor: Uuid) {
    sqlx::query!(
        "INSERT INTO world_actor_claims (actor_id, world_member_id)
         SELECT $1, id FROM world_members WHERE world_id = $2 AND user_id = $3",
        actor,
        world,
        user
    )
    .execute(&state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level)
         VALUES ($1, $2, $3, 'Editor')
         ON CONFLICT (actor_id, user_id) DO UPDATE SET level = 'Editor'",
        Uuid::now_v7(),
        actor,
        user
    )
    .execute(&state.pg)
    .await
    .unwrap();
}

/// The contract's cast: A (W's Game Master here) shares key `Ka`; B is a
/// player of W with a claimed character and no generator.
pub(crate) struct Cast {
    pub(crate) t: Table,
    /// A, the sharer: W's Game Master in [`cast`], a player in
    /// [`player_cast`].
    pub(crate) sharer: Uuid,
    pub(crate) b: Uuid,
    pub(crate) ka: Uuid,
    pub(crate) ka_secret: String,
}

pub(crate) async fn cast() -> Cast {
    let t = table();
    let mut db = test_db();
    let b = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, b, "Player");
    claim(&t.state, t.world, b, t.actor).await;
    let (ka, ka_secret) = connected_key(&t.state, t.gm).await;
    Cast {
        sharer: t.gm,
        t,
        b,
        ka,
        ka_secret,
    }
}

/// The contract's cast with G apart from A: A is a player of W who shares
/// `Ka`; G (`t.gm`) is W's Game Master; B a player with a claimed character.
pub(crate) async fn player_cast() -> Cast {
    let t = table();
    let mut db = test_db();
    let a = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, a, "Player");
    let b = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, b, "Player");
    claim(&t.state, t.world, b, t.actor).await;
    let (ka, ka_secret) = connected_key(&t.state, a).await;
    Cast {
        t,
        sharer: a,
        b,
        ka,
        ka_secret,
    }
}

/// A member of W with a character of their own there: (member, actor).
pub(crate) async fn member_with_character(c: &Cast, name: &str) -> (Uuid, Uuid) {
    let mut db = test_db();
    let m = insert_test_user(&mut db);
    insert_test_world_member(&mut db, c.t.world, m, "Player");
    let scene = crate::test_support::pg::insert_test_scene_named(&mut db, c.t.world, c.t.gm, name);
    let actor = crate::test_support::pg::insert_test_actor(&mut db, c.t.world, scene, c.t.gm);
    claim(&c.t.state, c.t.world, m, actor).await;
    (m, actor)
}

pub(crate) fn share_doc(connection: Uuid, world: Uuid, run_mode: &str) -> String {
    format!(
        r#"mutation {{ shareConnection(input: {{ kind: LOCAL_AI, connectionId: "{connection}",
             worldId: "{world}", rules: {{ runMode: {run_mode}, dailyCap: null,
             targets: OWN_CHARACTERS, sharerFirst: true }} }}) {{
             id kind connectionId connectionName world {{ id name }}
             rules {{ runMode dailyCap targets sharerFirst }} paused endedAt }} }}"#
    )
}

/// A shares `Ka` with W at once: the share's id.
pub(crate) async fn shared(c: &Cast) -> Uuid {
    let out = data(gql(&c.t.state, c.sharer, &share_doc(c.ka, c.t.world, "AT_ONCE")).await);
    out["shareConnection"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// A share document with every rule spelled out.
pub(crate) fn share_rules_doc(
    connection: Uuid,
    world: Uuid,
    run_mode: &str,
    cap: Option<i32>,
    targets: &str,
    sharer_first: bool,
) -> String {
    let cap = cap.map_or("null".to_owned(), |c| c.to_string());
    format!(
        r#"mutation {{ shareConnection(input: {{ kind: LOCAL_AI, connectionId: "{connection}",
             worldId: "{world}", rules: {{ runMode: {run_mode}, dailyCap: {cap},
             targets: {targets}, sharerFirst: {sharer_first} }} }}) {{ id }} }}"#
    )
}

/// A shares `Ka` with W under the given rules: the share's id.
pub(crate) async fn shared_with(
    c: &Cast,
    run_mode: &str,
    cap: Option<i32>,
    targets: &str,
    sharer_first: bool,
) -> Uuid {
    let doc = share_rules_doc(c.ka, c.t.world, run_mode, cap, targets, sharer_first);
    let out = data(gql(&c.t.state, c.sharer, &doc).await);
    out["shareConnection"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// The shared request a job was admitted through.
pub(crate) async fn request_of(state: &AppState, job: Uuid) -> Uuid {
    load(state, job).await.shared_request_id.expect("shared")
}

/// The approval a shared request stands at, and whether it counts.
pub(crate) async fn approval_of(state: &AppState, request: Uuid) -> (String, bool) {
    let row = sqlx::query!(
        "SELECT approval, counts FROM shared_requests WHERE id = $1",
        request
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    (row.approval, row.counts)
}

/// The notices of one kind written to `user`: (subject_ref, payload).
pub(crate) async fn notices_of(state: &AppState, user: Uuid, kind: &str) -> Vec<(Value, Value)> {
    sqlx::query!(
        "SELECT subject_ref, payload FROM account_notices
         WHERE account_id = $1 AND kind = $2 ORDER BY created_at",
        user,
        kind
    )
    .fetch_all(&state.pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| {
        (
            r.subject_ref.unwrap_or(Value::Null),
            r.payload.unwrap_or(Value::Null),
        )
    })
    .collect()
}

pub(crate) fn generate_doc(actor: Uuid, share: Uuid, prompt: &str) -> String {
    format!(
        r#"mutation {{ generateImage(input: {{ target: {{ kind: ACTOR, id: "{actor}",
             role: "portrait" }}, prompt: "{prompt}", shareId: "{share}" }}) {{
             id state sharedRequest {{ approval sharerName }} }} }}"#
    )
}

/// B asks A's share for a portrait: the job's id.
pub(crate) async fn ask(c: &Cast, share: Uuid, prompt: &str) -> Uuid {
    let out = data(gql(&c.t.state, c.b, &generate_doc(c.t.actor, share, prompt)).await);
    out["generateImage"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

pub(crate) async fn load(state: &AppState, id: Uuid) -> jobs::JobRow {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    jobs::load(&mut conn, id).await.unwrap().unwrap()
}

/// One claim by the key `secret`: the job id it was handed, if any.
pub(crate) async fn claim_with(state: &AppState, secret: &str) -> Option<Uuid> {
    let (status, body) = call(state, "POST", "/local-ai/claim", Some(secret), json!({})).await;
    match status {
        StatusCode::OK => body["job"]["id"].as_str().map(|s| s.parse().unwrap()),
        StatusCode::NO_CONTENT => None,
        other => panic!("claim answered {other}: {body}"),
    }
}

/// A claim that must hand out `job`, and the picture uploaded through it.
pub(crate) async fn make(state: &AppState, secret: &str, job: Uuid) {
    let (status, body) = call(state, "POST", "/local-ai/claim", Some(secret), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["job"]["id"], json!(job), "{body}");
    let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
    let (status, body) = put_picture(
        state,
        &url,
        "image/png",
        crate::test_support::tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

// ── T018: sharing, and the world's view ─────────────────────────────────

#[test]
fn the_owner_shares_a_generator_with_a_world_they_are_in_and_members_see_it() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared(&c).await;
        let mine = data(
            gql(
                &c.t.state,
                c.t.gm,
                "{ myConnectionShares { id kind connectionName world { id }
                   rules { runMode dailyCap targets sharerFirst } paused
                   recentRequests { id } } }",
            )
            .await,
        );
        let listed = &mine["myConnectionShares"];
        assert_eq!(listed.as_array().unwrap().len(), 1, "{mine}");
        assert_eq!(listed[0]["id"], json!(share));
        assert_eq!(listed[0]["kind"], json!("LOCAL_AI"));
        assert_eq!(listed[0]["connectionName"], json!("desktop"));
        assert_eq!(listed[0]["world"]["id"], json!(c.t.world));
        assert_eq!(
            listed[0]["rules"],
            json!({ "runMode": "AT_ONCE", "dailyCap": null, "targets": "OWN_CHARACTERS",
                    "sharerFirst": true })
        );

        // B, a member, sees it, ONLINE while the key is seen.
        let doc = format!(
            r#"{{ worldConnectionShares(worldId: "{}") {{ allowed
                 shares {{ id kind sharerName state remainingToday mine }} }} }}"#,
            c.t.world
        );
        let seen = data(gql(&c.t.state, c.b, &doc).await);
        let shares = &seen["worldConnectionShares"]["shares"];
        assert_eq!(seen["worldConnectionShares"]["allowed"], json!(true));
        assert_eq!(shares.as_array().unwrap().len(), 1, "{seen}");
        assert_eq!(shares[0]["id"], json!(share));
        assert_eq!(shares[0]["state"], json!("ONLINE"));
        assert_eq!(shares[0]["mine"], json!(false));
        assert_eq!(shares[0]["remainingToday"], Value::Null);

        // OFFLINE once the key has not been seen for a while.
        sqlx::query!(
            "UPDATE local_ai_keys SET last_seen_at = now() - interval '5 minutes' WHERE id = $1",
            c.ka
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        let seen = data(gql(&c.t.state, c.b, &doc).await);
        assert_eq!(
            seen["worldConnectionShares"]["shares"][0]["state"],
            json!("OFFLINE")
        );
    });
}

#[test]
fn sharing_with_a_world_one_is_not_in_reads_as_the_worlds_not_found() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let mut db = test_db();
        let stranger = insert_test_user(&mut db);
        let elsewhere = insert_test_world(&mut db, stranger);
        let refused = gql(&c.t.state, c.t.gm, &share_doc(c.ka, elsewhere, "AT_ONCE")).await;
        let visible = gql(
            &c.t.state,
            c.t.gm,
            &format!(r#"{{ worldConnectionShares(worldId: "{elsewhere}") {{ allowed }} }}"#),
        )
        .await;
        assert_eq!(answer(&refused, elsewhere), answer(&visible, elsewhere));
        assert_eq!(error_code(&refused), "FORBIDDEN");
    });
}

#[test]
fn a_second_live_share_of_one_key_with_one_world_is_refused() {
    with(&sharing_on(), || async {
        let c = cast().await;
        shared(&c).await;
        let again = gql(&c.t.state, c.t.gm, &share_doc(c.ka, c.t.world, "AT_ONCE")).await;
        assert_eq!(error_code(&again), "ALREADY_SHARED");
    });
}

// ── T019: the claim rows (contracts/sharing-paths.md C1–C4, C11) ────────

#[test]
fn a_shared_job_is_claimed_by_the_shared_key() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared(&c).await;
        let job = ask(&c, share, "a knight of the north").await;
        let row = load(&c.t.state, job).await;
        assert_eq!(row.requested_by, Some(c.b), "B asked");
        assert!(row.shared_request_id.is_some(), "through the share");
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(job));
        // The deadline runs from the claim, not from the admission (D8).
        let claimed = load(&c.t.state, job).await;
        assert_eq!(claimed.state, jobs::RUNNING);
        assert!(claimed.deadline_at > row.deadline_at, "{claimed:?}");
    });
}

#[test]
fn a_shared_job_is_never_claimed_by_another_key_of_the_sharer() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let (_, ka2) = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            let (row, secret) =
                crate::image_generation::worker_keys::create(&mut conn, c.t.gm, "laptop")
                    .await
                    .unwrap()
                    .unwrap();
            (row.id, secret)
        };
        let share = shared(&c).await;
        let job = ask(&c, share, "a knight").await;
        assert_eq!(claim_with(&c.t.state, &ka2).await, None);
        assert_eq!(load(&c.t.state, job).await.state, jobs::WAITING);
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(job));
    });
}

#[test]
fn the_askers_own_generator_never_takes_their_shared_job() {
    with(&sharing_on(), || async {
        let c = cast().await;
        // D, a member of W with a generator of their own.
        let mut db = test_db();
        let d = insert_test_user(&mut db);
        insert_test_world_member(&mut db, c.t.world, d, "Player");
        let scene = crate::test_support::pg::insert_test_scene_named(
            &mut db,
            c.t.world,
            c.t.gm,
            "Spec 125 D scene",
        );
        let actor = crate::test_support::pg::insert_test_actor(&mut db, c.t.world, scene, c.t.gm);
        claim(&c.t.state, c.t.world, d, actor).await;
        let (_, kd) = connected_key(&c.t.state, d).await;
        let share = shared(&c).await;
        let out = data(gql(&c.t.state, d, &generate_doc(actor, share, "a ranger")).await);
        let job: Uuid = out["generateImage"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(claim_with(&c.t.state, &kd).await, None);
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(job));
    });
}

#[test]
fn a_member_of_another_world_cannot_reach_the_share() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared(&c).await;
        // C: a member of world V only, with a character of their own there.
        let mut db = test_db();
        let cee = insert_test_user(&mut db);
        let v = insert_test_world(&mut db, cee);
        let scene = crate::test_support::pg::insert_test_scene(&mut db, v, cee);
        let actor = crate::test_support::pg::insert_test_actor(&mut db, v, scene, cee);
        let random = Uuid::now_v7();
        let theirs = gql(&c.t.state, cee, &generate_doc(actor, share, "a thief")).await;
        let nothing = gql(&c.t.state, cee, &generate_doc(actor, random, "a thief")).await;
        assert_eq!(
            answer(&theirs, share),
            (
                "No such shared generator".to_owned(),
                "\"NOT_FOUND\"".to_owned()
            )
        );
        assert_eq!(answer(&theirs, share), answer(&nothing, random));
        assert_eq!(
            refusals(&c.t.state, cee).await,
            vec!["graphql.generateImage.share", "graphql.generateImage.share"]
        );
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, None);
    });
}

#[test]
fn without_a_share_the_sharers_key_takes_only_the_sharers_jobs() {
    // C11: spec 124's claim rule, unchanged when nothing is shared.
    with(&sharing_on(), || async {
        let c = cast().await;
        let own = crate::image_generation::admission::admit(
            &c.t.state,
            &person(c.t.gm),
            portrait(c.t.actor, "the sharer's own"),
        )
        .await
        .unwrap();
        assert!(own.shared_request_id.is_none());
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(own.id));
        // B, with no share to name, asks nothing of A's generator.
        let refused = crate::image_generation::admission::admit(
            &c.t.state,
            &person(c.b),
            portrait(c.t.actor, "B's own"),
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused), "NO_GENERATOR_CONNECTED");
    });
}

#[path = "sharing_paths_tests.rs"]
mod sharing_paths;

#[path = "approval_tests.rs"]
mod approval;

#[path = "limits_tests.rs"]
mod limits;

#[path = "stop_tests.rs"]
mod stop;

#[path = "game_master_tests.rs"]
mod game_master;

#[path = "kinds_tests.rs"]
mod other_kinds;
