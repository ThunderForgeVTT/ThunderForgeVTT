//! Spec 125 T043/T044 (US3): the share's daily cap, its target scope,
//! sharer-first and turns, through the real admission and claim. A child of
//! `sharing::tests`, for its helpers.

use serde_json::json;
use uuid::Uuid;

use super::*;

/// The flag on, with room for several requests in flight per member.
fn roomy() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = sharing_on();
    vars.retain(|(k, _)| *k != "THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER");
    vars.push(("THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER", Some("4")));
    vars
}

fn retry_after(response: &async_graphql::Response) -> i64 {
    response.errors[0]
        .extensions
        .as_ref()
        .and_then(|x| x.get("retryAfterSeconds"))
        .map(|v| v.to_string().parse().unwrap())
        .expect("retryAfterSeconds")
}

async fn cancel(state: &AppState, user: Uuid, job: Uuid) {
    let out = gql(
        state,
        user,
        &format!(r#"mutation {{ cancelImageGeneration(jobId: "{job}") {{ id }} }}"#),
    )
    .await;
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

#[test]
fn the_daily_cap_refuses_with_when_it_resets_and_counts_only_what_counts() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", Some(3), "OWN_CHARACTERS", true).await;
        let mut asked = Vec::new();
        for n in 0..3 {
            asked.push(ask(&c, share, &format!("knight {n}")).await);
        }
        let fourth = gql(&c.t.state, c.b, &generate_doc(c.t.actor, share, "a fourth")).await;
        assert_eq!(
            error_code(&fourth),
            "SHARE_DAILY_CAP",
            "{:?}",
            fourth.errors
        );
        let retry = retry_after(&fourth);
        assert!(retry > 86_000 && retry <= 86_400, "{retry}");
        assert_eq!(
            refusals(&c.t.state, c.b).await.last().map(String::as_str),
            Some("share.cap")
        );
        // A request that ended unmade no longer counts toward the cap.
        cancel(&c.t.state, c.b, asked[0]).await;
        let request = request_of(&c.t.state, asked[0]).await;
        assert!(!approval_of(&c.t.state, request).await.1, "uncounted");
        ask(&c, share, "a fourth, now").await;

        // The world's list says where B stands.
        let seen = data(
            gql(
                &c.t.state,
                c.b,
                &format!(
                    r#"{{ worldConnectionShares(worldId: "{}") {{ shares {{ state
                         remainingToday resetsAt }} }} }}"#,
                    c.t.world
                ),
            )
            .await,
        );
        let mine = &seen["worldConnectionShares"]["shares"][0];
        assert_eq!(mine["state"], json!("AT_LIMIT"), "{seen}");
        assert_eq!(mine["remainingToday"], json!(0));
        assert!(mine["resetsAt"].is_string());
        // And the Generate dialog's choices.
        let status = data(
            gql(
                &c.t.state,
                c.b,
                &format!(
                    r#"{{ imageGenerationStatus(worldId: "{}") {{ available generators {{ shareId
                         state remainingToday resetsAt }} }} }}"#,
                    c.t.world
                ),
            )
            .await,
        );
        let choice = status["imageGenerationStatus"]["generators"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["shareId"] == json!(share))
            .cloned()
            .expect("the share is a choice");
        assert_eq!(choice["state"], json!("AT_LIMIT"));
        assert!(choice["resetsAt"].is_string());
        // Owner, 2026-12-22: Generate stays offered while a generator is
        // listed, so the dialog can say why it cannot be used now.
        assert_eq!(status["imageGenerationStatus"]["available"], json!(true));
    });
}

#[test]
fn the_sharer_naming_their_own_share_is_never_capped() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", Some(1), "OWN_CHARACTERS", true).await;
        for n in 0..2 {
            let own = data(
                gql(
                    &c.t.state,
                    c.sharer,
                    &generate_doc(c.t.actor, share, &format!("mine {n}")),
                )
                .await,
            );
            assert_eq!(
                own["generateImage"]["sharedRequest"],
                serde_json::Value::Null
            );
            // Made, so the generator (capacity 1) is free for the next.
            let id: Uuid = own["generateImage"]["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap();
            done(&c.t.state, id).await;
        }
    });
}

#[test]
fn own_characters_only_refuses_anything_else_naming_what_may_be_asked() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", None, "OWN_CHARACTERS", true).await;
        // An actor B may change but has not claimed.
        let other = {
            let mut db = test_db();
            let scene = crate::test_support::pg::insert_test_scene_named(
                &mut db,
                c.t.world,
                c.t.gm,
                "Spec 125 other scene",
            );
            crate::test_support::pg::insert_test_actor(&mut db, c.t.world, scene, c.t.gm)
        };
        sqlx::query!(
            "INSERT INTO world_actor_permissions (id, actor_id, user_id, level)
             VALUES ($1, $2, $3, 'Editor')",
            Uuid::now_v7(),
            other,
            c.b
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        let refused = gql(&c.t.state, c.b, &generate_doc(other, share, "not mine")).await;
        assert_eq!(error_code(&refused), "SHARE_TARGET", "{:?}", refused.errors);
        assert!(
            refused.errors[0]
                .message
                .contains("your own characters' portraits and tokens"),
            "{}",
            refused.errors[0].message
        );
        assert_eq!(
            refusals(&c.t.state, c.b).await.last().map(String::as_str),
            Some("share.target")
        );
        // B's own character's token is fine.
        let token = format!(
            r#"mutation {{ generateImage(input: {{ target: {{ kind: ACTOR, id: "{}",
                 role: "token" }}, prompt: "a token", shareId: "{share}" }}) {{ id }} }}"#,
            c.t.actor
        );
        data(gql(&c.t.state, c.b, &token).await);
    });
}

#[test]
fn the_game_master_is_capped_like_any_member() {
    with(&roomy(), || async {
        let c = player_cast().await;
        let doc = share_rules_doc(
            c.ka,
            c.t.world,
            "AT_ONCE",
            Some(1),
            "WHAT_THEY_MAY_CHANGE",
            true,
        );
        let share: Uuid = data(gql(&c.t.state, c.sharer, &doc).await)["shareConnection"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        data(gql(&c.t.state, c.t.gm, &generate_doc(c.t.actor, share, "first")).await);
        let second = gql(
            &c.t.state,
            c.t.gm,
            &generate_doc(c.t.actor, share, "second"),
        )
        .await;
        assert_eq!(error_code(&second), "SHARE_DAILY_CAP");
    });
}

#[test]
fn a_paused_world_refuses_shared_requests_and_approvals_until_play_resumes() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let job = ask(&c, share, "a knight").await;
        let request = request_of(&c.t.state, job).await;
        let operator = insert_test_user(&mut test_db());
        let pause = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_play_pauses
               (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by,
                updated_by)
             VALUES ($1, $2, 'A World', $3, 'operator', 'Spec 125 test pause', $3, $3)",
            pause,
            c.t.world,
            operator,
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        let (d, actor) = member_with_character(&c, "Spec 125 paused").await;
        let refused = gql(&c.t.state, d, &generate_doc(actor, share, "while paused")).await;
        assert_eq!(
            error_code(&refused),
            "WORLD_PLAY_PAUSED",
            "{:?}",
            refused.errors
        );
        let approve = format!(
            r#"mutation {{ approveSharedRequest(sharedRequestId: "{request}") {{ approval }} }}"#
        );
        let refused = gql(&c.t.state, c.sharer, &approve).await;
        assert_eq!(error_code(&refused), "WORLD_PLAY_PAUSED");
        assert_eq!(approval_of(&c.t.state, request).await.0, "awaiting");
        sqlx::query!(
            "UPDATE world_play_pauses
                SET lifted_at = now(), lifted_by = $2, lifted_by_name = 'operator',
                    lift_grounds = 'Spec 125 test lift'
              WHERE id = $1",
            pause,
            operator,
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        let approved = data(gql(&c.t.state, c.sharer, &approve).await);
        assert_eq!(
            approved["approveSharedRequest"]["approval"],
            json!("APPROVED")
        );
    });
}

// ── T044: sharer first, and turns (SC-004, SC-005) ─────────────────────

/// Ends a claimed job, so the generator is free for the next claim.
async fn done(state: &AppState, job: Uuid) {
    sqlx::query!(
        "UPDATE image_generation_jobs SET state = 'failed', reason_code = 'other',
                finished_at = now() WHERE id = $1",
        job
    )
    .execute(&state.pg)
    .await
    .unwrap();
}

#[test]
fn the_sharers_own_picture_goes_first_and_a_running_one_is_never_interrupted() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", None, "OWN_CHARACTERS", true).await;
        let theirs = ask(&c, share, "B's knight").await;
        let own = crate::image_generation::admission::admit(
            &c.t.state,
            &person(c.sharer),
            portrait(c.t.actor, "A's own"),
        )
        .await
        .unwrap();
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(own.id));
        done(&c.t.state, own.id).await;
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(theirs));

        // B's is running; A's next own picture waits behind it.
        let own = crate::image_generation::admission::admit(
            &c.t.state,
            &person(c.sharer),
            portrait(c.t.actor, "A's second"),
        )
        .await
        .unwrap();
        assert_eq!(load(&c.t.state, theirs).await.state, jobs::RUNNING);
        assert_eq!(load(&c.t.state, own.id).await.state, jobs::WAITING);
    });
}

#[test]
fn without_sharer_first_the_sharers_own_picture_takes_its_turn() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", None, "OWN_CHARACTERS", false).await;
        let theirs = ask(&c, share, "B's knight").await;
        let own = crate::image_generation::admission::admit(
            &c.t.state,
            &person(c.sharer),
            portrait(c.t.actor, "A's own"),
        )
        .await
        .unwrap();
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(theirs));
        done(&c.t.state, theirs).await;
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(own.id));
    });
}

#[test]
fn members_take_turns_so_no_one_waits_behind_anothers_batch() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", None, "OWN_CHARACTERS", true).await;
        // B asks three times first; five others once each after.
        let mut owner_of = std::collections::HashMap::new();
        for n in 0..3 {
            owner_of.insert(ask(&c, share, &format!("B {n}")).await, c.b);
        }
        for n in 0..5 {
            let (m, actor) = member_with_character(&c, &format!("Spec 125 turn {n}")).await;
            let out = data(gql(&c.t.state, m, &generate_doc(actor, share, "mine")).await);
            let job: Uuid = out["generateImage"]["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap();
            owner_of.insert(job, m);
        }
        let mut order = Vec::new();
        for _ in 0..8 {
            let job = claim_with(&c.t.state, &c.ka_secret)
                .await
                .expect("a job to hand out");
            order.push(owner_of[&job]);
            done(&c.t.state, job).await;
        }
        let b_turns: Vec<usize> = order
            .iter()
            .enumerate()
            .filter(|(_, who)| **who == c.b)
            .map(|(i, _)| i + 1)
            .collect();
        assert_eq!(b_turns, vec![1, 7, 8], "{order:?}");
    });
}
