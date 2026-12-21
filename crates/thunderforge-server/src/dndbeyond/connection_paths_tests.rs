//! Spec 124 US3 (T025–T028): a saved D&D Beyond sign-in serves only its
//! owner's imports; another person's import, job or session is answered as
//! one that does not exist. A child of the worker's tests, for the stand-in
//! D&D Beyond and its table.

use super::*;

fn signed_in(user_id: Uuid, is_admin: bool) -> crate::auth_middleware::AuthenticatedUser {
    crate::auth_middleware::AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin,
        role: if is_admin { "Admin" } else { "Player" }.into(),
        disabled: false,
    }
}

async fn gql(state: &AppState, user: Uuid, is_admin: bool, query: &str) -> async_graphql::Response {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .finish()
    .execute(async_graphql::Request::new(query).data(signed_in(user, is_admin)))
    .await
}

/// The refusal's words and code.
fn refusal_of(response: &async_graphql::Response) -> (String, String) {
    let e = response.errors.first().expect("refused");
    let code = e
        .extensions
        .as_ref()
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string())
        .unwrap_or_default();
    (e.message.clone(), code)
}

/// Every path that names one import, as a GraphQL document.
fn job_probes(id: Uuid) -> Vec<(&'static str, String)> {
    vec![
        (
            "dndBeyondImportJob",
            format!(r#"{{ dndBeyondImportJob(jobId: "{id}") {{ id }} }}"#),
        ),
        (
            "dndBeyondImportReview",
            format!(r#"{{ dndBeyondImportReview(jobId: "{id}") {{ jobId }} }}"#),
        ),
        (
            "dndBeyondImportPlan",
            format!(r#"{{ dndBeyondImportPlan(jobId: "{id}") {{ planHash }} }}"#),
        ),
        (
            "acceptDndBeyondImport",
            format!(
                r#"mutation {{ acceptDndBeyondImport(input: {{ jobId: "{id}", planHash: "x", overwritePlayState: [], clearDescription: false }}) {{ id }} }}"#
            ),
        ),
        (
            "cancelDndBeyondImport",
            format!(r#"mutation {{ cancelDndBeyondImport(jobId: "{id}") {{ id }} }}"#),
        ),
    ]
}

/// A player of the table's world, holding (claimed, Editor) its character.
fn player(t: &Table) -> Uuid {
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, user, "Player");
    let (actor, world) = (t.actor, t.world);
    let now = chrono::Utc::now().naive_utc();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, created_at, updated_at)
                 VALUES ($1, $2, $3, 'Editor', $4, $4)",
                Uuid::now_v7(),
                actor,
                user,
                now
            )
            .execute(&mut *c)
            .await
            .unwrap();
            sqlx::query!(
                "INSERT INTO world_actor_claims (actor_id, world_member_id)
                 SELECT $1, id FROM world_members WHERE world_id = $2 AND user_id = $3",
                actor,
                world,
                user
            )
            .execute(&mut *c)
            .await
            .unwrap();
        })
    });
    user
}

async fn save_session(t: &Table, user: Uuid, cookie: &str) {
    let sealer = t.state.dndbeyond.sealer.clone().unwrap();
    crate::user_credentials::save(
        &t.state.pg,
        sealer.as_ref(),
        user,
        crate::user_credentials::DNDBEYOND_SESSION,
        &SecretString::from(cookie),
    )
    .await
    .unwrap();
}

async fn session_meta(t: &Table, user: Uuid) -> crate::user_credentials::CredentialMeta {
    crate::user_credentials::meta(
        &t.state.pg,
        user,
        crate::user_credentials::DNDBEYOND_SESSION,
    )
    .await
    .unwrap()
    .unwrap()
}

/// A job of `user`'s onto the table's character.
async fn start_as(t: &Table, user: Uuid, character_id: i64) -> Uuid {
    let mut tx = t.state.pg.begin().await.unwrap();
    let id = jobs::insert(
        &mut tx,
        &jobs::NewJob {
            user_id: user,
            world_id: t.world,
            actor_id: Some(t.actor),
            new_actor_label: None,
            character_id,
            sheet_owner: "someone".into(),
            assistant_connection_id: None,
            assistant_client: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn work_as(t: &Table, user: Uuid) {
    let job = claim_one(&t.state, Some(user)).await.unwrap().unwrap();
    run_job(&t.state, job).await;
}

// ── T025: the Game Master importing a player's character ───────────────

#[tokio::test]
async fn a_game_master_importing_a_players_private_character_never_uses_the_players_sign_in() {
    let t = table(Stand::Private {
        cookie: "players-cookie",
    })
    .await;
    let a = player(&t);
    save_session(&t, a, "players-cookie").await;

    // The Game Master has no sign-in saved: private, so it fails as private.
    let id = t.start(11).await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(job.state, jobs::FAILED);
    assert_eq!(job.reason_code.as_deref(), Some("NOT_FOUND"));
    assert!(!job.used_session, "no sign-in was used");
    assert!(
        session_meta(&t, a).await.last_used_at.is_none(),
        "the player's sign-in was opened for the Game Master's import"
    );

    // With their own (wrong for this character), the Game Master's is the
    // one sent: D&D Beyond refuses it, and only it is marked.
    save_session(&t, t.gm, "game-masters-cookie").await;
    let id = t.start(12).await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(job.reason_code.as_deref(), Some("SESSION_EXPIRED"));
    assert!(session_meta(&t, t.gm).await.refused_at.is_some());
    let theirs = session_meta(&t, a).await;
    assert!(theirs.last_used_at.is_none() && theirs.refused_at.is_none());

    // The player's own import uses the player's.
    let id = start_as(&t, a, 13).await;
    work_as(&t, a).await;
    let job = t.job(id).await;
    assert_eq!(
        job.state,
        jobs::READY_FOR_REVIEW,
        "{:?}",
        job.reason_message
    );
    assert!(job.used_session);
}

// ── T026: no field or tool gives any part of a saved sign-in ───────────

#[tokio::test]
async fn no_field_or_tool_returns_a_saved_sign_in() {
    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish();
    let sdl = schema.sdl();
    let mut names = Vec::new();
    for ty in ["DndBeyondConnection", "DndBeyondSessionStatus"] {
        let answer = schema
            .execute(format!(
                r#"{{ __type(name: "{ty}") {{ fields {{ name }} }} }}"#
            ))
            .await
            .data
            .into_json()
            .unwrap();
        names.push(
            answer["__type"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(names[0], ["username", "session", "canStoreSession"]);
    assert_eq!(names[1], ["savedAt", "lastUsedAt", "refusedAt", "hint"]);
    // No assistant tool reads or sets a sign-in (spec 107 FR-029).
    let surface = crate::mcp::mount::surface_from_sdl(&sdl).unwrap();
    for tool in surface.tools() {
        let name = tool.name.to_lowercase();
        assert!(
            !(name.contains("dndbeyond")
                && (name.contains("session") || name.contains("connection"))),
            "{} reaches a sign-in",
            tool.name
        );
    }

    // The hint is masked down to four characters, shown to its owner only.
    let t = table(Stand::Missing).await;
    let a = player(&t);
    save_session(&t, a, "a-long-secret-cookie-WXYZ").await;
    let query = "{ myDndBeyondConnection { session { hint } } }";
    let mine = gql(&t.state, a, false, query)
        .await
        .data
        .into_json()
        .unwrap();
    assert_eq!(mine["myDndBeyondConnection"]["session"]["hint"], "••••WXYZ");
    // Anyone else, administrator or not, asks for their own and sees theirs.
    let mut db = test_db();
    let admin = insert_test_user(&mut db);
    for (other, is_admin) in [(t.gm, false), (admin, true)] {
        let theirs = gql(&t.state, other, is_admin, query).await;
        let theirs = theirs.data.into_json().unwrap();
        assert!(
            theirs["myDndBeyondConnection"]["session"].is_null(),
            "another person's sign-in leaked"
        );
    }
}

// ── T027: imports listed and probed as their person's only ─────────────

#[tokio::test]
async fn another_members_imports_are_not_listed_and_read_as_no_import() {
    let t = table(Stand::Sheet(FIGHTER)).await;
    let a = player(&t);
    let theirs = start_as(&t, t.gm, 21).await;
    let mine = start_as(&t, a, 22).await;
    let listed = gql(
        &t.state,
        a,
        false,
        &format!(
            r#"{{ actorDndBeyondImportJobs(actorId: "{}") {{ id }} }}"#,
            t.actor
        ),
    )
    .await;
    assert!(listed.errors.is_empty(), "{:?}", listed.errors);
    assert_eq!(
        listed.data.into_json().unwrap()["actorDndBeyondImportJobs"],
        serde_json::json!([{ "id": mine }]),
        "only A's own import"
    );

    let random = Uuid::now_v7();
    for ((name, other), (_, nothing)) in job_probes(theirs).into_iter().zip(job_probes(random)) {
        let other = gql(&t.state, a, false, &other).await;
        let nothing = gql(&t.state, a, false, &nothing).await;
        assert_eq!(refusal_of(&other), refusal_of(&nothing), "{name}");
    }
    assert_eq!(t.job(theirs).await.state, jobs::QUEUED, "unchanged");
}

// ── T028: removed from the world before the import applies ─────────────

#[tokio::test]
async fn an_import_whose_starter_left_the_world_is_refused_at_apply() {
    let t = table(Stand::Sheet(FIGHTER)).await;
    let a = player(&t);
    let id = start_as(&t, a, 31).await;
    work_as(&t, a).await;
    let job = t.job(id).await;
    assert_eq!(
        job.state,
        jobs::READY_FOR_REVIEW,
        "{:?}",
        job.reason_message
    );
    t.accept(
        id,
        AcceptedReview {
            plan_hash: job.plan_hash.clone().unwrap(),
            corrections: None,
            overwrite_play_state: vec![],
            clear_description: false,
        },
    )
    .await;
    crate::graphql::mutations_invites::remove_member_impl(&t.state, t.gm, t.world, a)
        .await
        .expect("the Game Master removes A");
    work_as(&t, a).await;
    let job = t.job(id).await;
    assert_ne!(job.state, jobs::DONE, "applied after A left the world");
}
