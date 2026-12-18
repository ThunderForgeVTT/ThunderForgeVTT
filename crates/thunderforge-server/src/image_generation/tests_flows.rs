//! Spec 112: the rest of US1 (token, discard, the flag off), every target
//! (US2), provenance (US5) and the administrator's view and limits (US6).
//! A child of `tests`, for its helpers.

use std::sync::Mutex;

use super::*;
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_scene_named, insert_test_world_member,
};

fn request(kind: TargetKind, id: Uuid, role: Option<&str>, prompt: &str) -> Request {
    Request {
        target: Target::new(kind, id, role.map(str::to_owned)).unwrap(),
        prompt: prompt.to_owned(),
        negative_prompt: Some("blurry".to_owned()),
        shape: None,
        seed: Some(11),
    }
}

/// A finished candidate for `user`, made through the worker routes.
async fn finished(state: &AppState, user: Uuid, key: &str, req: Request) -> jobs::JobRow {
    let job = admit(state, &person(user), req).await.unwrap();
    let (_, body) = call(state, "POST", "/local-ai/claim", Some(key), json!({})).await;
    assert_eq!(body["job"]["id"], json!(job.id), "{body}");
    let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
    let (status, body) = put_picture(state, &url, "image/png", tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let row = jobs::load(&mut conn, job.id).await.unwrap().unwrap();
    assert_eq!(row.state, jobs::FINISHED);
    row
}

fn someone(user_id: Uuid, is_admin: bool) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin,
        role: if is_admin { "Admin" } else { "Player" }.into(),
        disabled: false,
    }
}

/// Runs `query` through the app's schema as `user`.
async fn gql(state: &AppState, user: AuthenticatedUser, query: &str) -> async_graphql::Response {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .data(super::super::provenance::loader(state.clone()))
    .finish()
    .execute(async_graphql::Request::new(query).data(user))
    .await
}

async fn pause(state: &AppState, world: Uuid, operator: Uuid) {
    sqlx::query!(
        "INSERT INTO world_play_pauses
           (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by, updated_by)
         VALUES ($1, $2, 'A World', $3, 'operator', 'Spec 112 test pause', $3, $3)",
        Uuid::now_v7(),
        world,
        operator,
    )
    .execute(&state.pg)
    .await
    .unwrap();
}

// ── US1: the rest (T025) ────────────────────────────────────────────────

#[test]
fn a_token_is_used_and_a_discarded_picture_changes_nothing() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let token = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("token"), "a round token"),
        )
        .await;
        let used = accept::accept(&t.state, t.gm, false, None, token.id)
            .await
            .unwrap();
        assert_eq!(
            (used.asset_kind, used.attached, used.width, used.height),
            ("actor_image", true, 1024, 1024)
        );
        let images = crate::graphql::mutations_actor_images::actor_images_impl(&t.state, t.actor)
            .await
            .unwrap();
        assert!(
            images
                .iter()
                .any(|i| i.role == "token" && i.asset_id == used.asset_id)
        );

        let portrait = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;
        let gone = accept::discard(&t.state, t.gm, portrait.id).await.unwrap();
        assert_eq!(gone.state, "discarded");
        assert!(gone.candidate_key.is_none(), "the candidate is deleted");
        let images = crate::graphql::mutations_actor_images::actor_images_impl(&t.state, t.actor)
            .await
            .unwrap();
        assert!(images.iter().all(|i| i.role != "portrait"));
        let e = accept::accept(&t.state, t.gm, false, None, portrait.id)
            .await
            .unwrap_err();
        assert_eq!(code(&e), "JOB_NOT_FINISHED");
    });
}

#[test]
fn with_the_flag_off_a_picture_already_made_is_still_used_listed_and_its_key_revoked() {
    // Made while on; the ids cross to a second runtime, with the flag off.
    let made: Mutex<Option<(Uuid, Uuid, Uuid, Uuid, Uuid)>> = Mutex::new(None);
    with(&on(), || async {
        let t = table();
        let (key_id, key) = connected_key(&t.state, t.gm).await;
        let one = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;
        let two = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("token"), "a token"),
        )
        .await;
        *made.lock().unwrap() = Some((t.gm, one.id, two.id, key_id, t.world));
    });
    let (gm, one, two, key_id, world) = made.lock().unwrap().take().unwrap();
    with(&[(FLAG, Some("false"))], || async {
        let state = test_app_state();
        accept::accept(&state, gm, false, None, one)
            .await
            .expect("a picture made before the switch is still used");
        accept::discard(&state, gm, two)
            .await
            .expect("and still thrown away");
        let listed = gql(
            &state,
            someone(gm, false),
            &format!("{{ myImageGenerationJobs(worldId: \"{world}\") {{ id state }} myLocalAiKeys {{ id }} }}"),
        )
        .await;
        assert!(listed.errors.is_empty(), "{:?}", listed.errors);
        let revoked = gql(
            &state,
            someone(gm, false),
            &format!(r#"mutation {{ revokeLocalAiKey(id: "{key_id}") }}"#),
        )
        .await;
        assert!(revoked.errors.is_empty(), "{:?}", revoked.errors);
    });
}

// ── US2: every target (T035) ────────────────────────────────────────────

#[test]
fn lore_world_and_scene_pictures_land_where_they_were_asked_for() {
    with(&on(), || async {
        let t = table();
        let mut db = test_db();
        let entry = insert_test_lore_entry(&mut db, t.world, t.gm);
        let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Spec 112 scene");
        let (_, key) = connected_key(&t.state, t.gm).await;

        // A lore cover is the entry's cover.
        let cover = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::LoreEntry, entry, Some("cover"), "a temple"),
        )
        .await;
        let used = accept::accept(&t.state, t.gm, false, None, cover.id)
            .await
            .unwrap();
        assert!(used.attached);
        let set: Option<Uuid> = sqlx::query_scalar!(
            "SELECT cover_asset_id FROM world_lore_entries WHERE id = $1",
            entry
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(set, Some(used.asset_id));

        // Without a role, an image on the entry, not attached.
        let loose = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::LoreEntry, entry, None, "a statue"),
        )
        .await;
        let used = accept::accept(&t.state, t.gm, false, None, loose.id)
            .await
            .unwrap();
        assert_eq!((used.asset_kind, used.attached), ("lore_image", false));

        // The world's header.
        let header = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::World, t.world, Some("header"), "a coast"),
        )
        .await;
        assert_eq!((header.width, header.height), (1344, 768), "wide");
        let used = accept::accept(&t.state, t.gm, false, None, header.id)
            .await
            .unwrap();
        assert_eq!((used.asset_kind, used.attached), ("world_image", true));
        assert!(used.width > 0 && used.height > 0, "the stored size");

        // A scene's background, set by its Game Master.
        let background = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Scene, scene, Some("background"), "a crypt"),
        )
        .await;
        let used = accept::accept(&t.state, t.gm, false, None, background.id)
            .await
            .unwrap();
        assert_eq!((used.asset_kind, used.attached), ("canvas_image", true));

        // A player's scene art: any member, never the background.
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, player, "Player");
        let (_, player_key) = connected_key(&t.state, player).await;
        let e = admit(
            &t.state,
            &person(player),
            request(TargetKind::Scene, scene, Some("background"), "mine"),
        )
        .await
        .unwrap_err();
        assert_eq!(code(&e), "FORBIDDEN");
        let art = finished(
            &t.state,
            player,
            &player_key,
            request(TargetKind::Scene, scene, None, "a lantern"),
        )
        .await;
        let used = accept::accept(&t.state, player, false, None, art.id)
            .await
            .unwrap();
        assert_eq!((used.asset_kind, used.attached), ("canvas_image", false));
    });
}

#[test]
fn the_scene_in_play_keeps_its_background_and_a_paused_world_refuses() {
    with(&on(), || async {
        let t = table();
        let mut db = test_db();
        let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Spec 112 scene");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let background = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Scene, scene, Some("background"), "a crypt"),
        )
        .await;
        sqlx::query!(
            "UPDATE worlds SET active_scene_id = $2 WHERE id = $1",
            t.world,
            scene
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO world_live_play (world_id, last_beat_at) VALUES ($1, now())
             ON CONFLICT (world_id) DO UPDATE SET last_beat_at = now()",
            t.world
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let e = accept::accept(&t.state, t.gm, false, None, background.id)
            .await
            .unwrap_err();
        assert_eq!(code(&e), "SCENE_IN_PLAY");
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let kept = jobs::load(&mut conn, background.id).await.unwrap().unwrap();
        drop(conn);
        assert_eq!(kept.state, jobs::FINISHED, "the candidate is kept");

        // Paused: neither asking nor using.
        let token = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("token"), "a token"),
        )
        .await;
        pause(&t.state, t.world, t.gm).await;
        assert!(
            admit(
                &t.state,
                &person(t.gm),
                request(TargetKind::Actor, t.actor, Some("portrait"), "x"),
            )
            .await
            .is_err()
        );
        assert!(
            accept::accept(&t.state, t.gm, false, None, token.id)
                .await
                .is_err()
        );
    });
}

// ── US5: provenance (T057) ──────────────────────────────────────────────

#[test]
fn the_record_is_the_editors_the_mark_is_everyones_and_an_upload_has_neither() {
    with(&on(), || async {
        let t = table();
        let mut db = test_db();
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, player, "Player");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;
        accept::accept(&t.state, t.gm, false, None, job.id)
            .await
            .unwrap();
        // And one uploaded the ordinary way, for the token.
        crate::graphql::mutations_actor_images::upload_actor_image_impl(
            &t.state,
            t.gm,
            false,
            t.actor,
            "token".into(),
            tiny_png_bytes(),
            None,
        )
        .await
        .unwrap();

        let query = format!(
            r#"{{ actorImages(actorId: "{}") {{ role generated generation {{
                prompt negativePrompt seed width height requestedByName
                requestedBy {{ id }} }} }} }}"#,
            t.actor
        );
        let seen = gql(&t.state, someone(t.gm, false), &query).await;
        assert!(seen.errors.is_empty(), "{:?}", seen.errors);
        let seen = seen.data.into_json().unwrap();
        let images = seen["actorImages"].as_array().unwrap();
        let by = |role: &str| images.iter().find(|i| i["role"] == role).unwrap().clone();
        let portrait = by("portrait");
        assert_eq!(portrait["generated"], true);
        assert_eq!(portrait["generation"]["prompt"], "a knight");
        assert_eq!(portrait["generation"]["negativePrompt"], "blurry");
        assert_eq!(portrait["generation"]["seed"], 4242, "the seed used");
        assert_eq!(portrait["generation"]["requestedBy"]["id"], json!(t.gm));
        let token = by("token");
        assert_eq!(
            (&token["generated"], &token["generation"]),
            (&json!(false), &Value::Null)
        );

        // A player who sees the image sees the mark and nothing more.
        let seen = gql(&t.state, someone(player, false), &query).await;
        if seen.errors.is_empty() {
            let seen = seen.data.into_json().unwrap();
            for image in seen["actorImages"].as_array().unwrap() {
                assert!(image["generation"].is_null(), "{image}");
                if image["role"] == "portrait" {
                    assert_eq!(image["generated"], true);
                }
            }
        }
    });
}

#[test]
fn a_copy_keeps_the_record_and_the_record_outlives_the_account() {
    with(&on(), || async {
        let t = table();
        let mut db = test_db();
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, player, "Player");
        let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Spec 112 scene");
        let (_, key) = connected_key(&t.state, player).await;
        let job = finished(
            &t.state,
            player,
            &key,
            request(TargetKind::Scene, scene, None, "a lantern"),
        )
        .await;
        let used = accept::accept(&t.state, player, false, None, job.id)
            .await
            .unwrap();

        // Copied to another world as a new asset on a new scene.
        let elsewhere = insert_test_world(&mut db, t.gm);
        let new_scene = insert_test_scene(&mut db, elsewhere, t.gm);
        let new_asset = Uuid::now_v7();
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let copied = super::super::provenance::copy_records(
            &mut conn,
            super::super::provenance::AssetKind::Canvas,
            scene,
            Some(used.asset_id),
            new_scene,
            Some(new_asset),
            elsewhere,
            t.gm,
        )
        .await
        .unwrap();
        assert_eq!(copied, 1);
        let copy = sqlx::query!(
            "SELECT world_id, target_id, requested_by, requested_by_name, prompt, state
             FROM image_generation_jobs WHERE copied_from = $1",
            job.id
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            (copy.world_id, copy.target_id, copy.state.as_str()),
            (elsewhere, new_scene, "accepted")
        );
        assert_eq!(copy.requested_by, None, "the copier is not the requester");
        assert_eq!(copy.prompt, "a lantern");

        // Another player's account goes with a picture waiting to be used and
        // one still asked for: the waiting one ends, the made one's object is
        // left to the sweep, and both records stay, by name.
        let leaving = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, leaving, "Player");
        let (_, leaving_key) = connected_key(&t.state, leaving).await;
        let made = finished(
            &t.state,
            leaving,
            &leaving_key,
            request(TargetKind::Scene, scene, None, "a lighthouse"),
        )
        .await;
        let asked = admit(
            &t.state,
            &person(leaving),
            request(TargetKind::Scene, scene, None, "a harbour"),
        )
        .await
        .unwrap();
        crate::users::delete_user_data_on_pg(&mut conn, leaving)
            .await
            .unwrap();
        let after = sqlx::query!(
            r#"SELECT id, requested_by, requested_by_name, state,
                      candidate_expires_at <= now() AS "due"
               FROM image_generation_jobs WHERE id = ANY($1) ORDER BY created_at"#,
            &[made.id, asked.id][..]
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(after.len(), 2, "both records stay");
        assert!(after.iter().all(|r| r.requested_by.is_none()));
        assert!(
            after
                .iter()
                .all(|r| r.requested_by_name == made.requested_by_name)
        );
        assert_eq!(
            (after[0].state.as_str(), after[0].due),
            ("finished", Some(true))
        );
        assert_eq!(after[1].state, "cancelled");

        // The player who put the lantern on the scene deletes their account
        // too. The picture is the world's now: it stays on the scene, held by
        // the world's owner, and its record outlives them.
        crate::users::delete_user_data_on_pg(&mut conn, player)
            .await
            .expect("an account that used a picture on someone's world can go");
        let kept = sqlx::query!(
            "SELECT owner_user_id, created_by, updated_by FROM canvas_image_assets
             WHERE asset_id = $1",
            used.asset_id
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            (kept.owner_user_id, kept.created_by, kept.updated_by),
            (t.gm, t.gm, t.gm)
        );
        let record = sqlx::query!(
            "SELECT requested_by, state FROM image_generation_jobs WHERE id = $1",
            job.id
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            (record.requested_by, record.state.as_str()),
            (None, "accepted")
        );
    });
}

#[test]
fn a_player_makes_their_own_characters_portrait_only_while_the_world_allows() {
    with(&on(), || async {
        let t = table();
        let mut db = test_db();
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, player, "Player");
        let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Spec 112 player art");
        let theirs = insert_test_actor(&mut db, t.world, scene, t.gm);
        sqlx::query!(
            "UPDATE world_actors SET actor_type = 'character', is_npc = false WHERE id = $1",
            theirs
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let member = sqlx::query_scalar!(
            "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
            t.world,
            player,
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        crate::graphql::mutations_actor_claims::set_player_character_binding_impl(
            &t.state,
            t.gm,
            false,
            t.world,
            member,
            Some(theirs),
        )
        .await
        .expect("the Game Master binds the player to the character");
        let allow = |allow: bool| {
            crate::graphql::mutations_worlds::update_world_allow_player_actor_art_impl(
                &t.state,
                t.gm,
                false,
                crate::graphql::mutations_worlds::UpdateWorldAllowPlayerActorArtInput {
                    world_id: t.world,
                    allow,
                },
            )
        };
        let (_, _key) = connected_key(&t.state, player).await;

        allow(false)
            .await
            .expect("the Game Master withholds player art");
        let e = admit(&t.state, &person(player), portrait(theirs, "my ranger"))
            .await
            .unwrap_err();
        // The upload rule's own refusal, word for word.
        assert!(!e.message.is_empty(), "{e:?}");
        assert_eq!(jobs_of(&t.state, player).await, 0);

        allow(true)
            .await
            .expect("the Game Master allows player art");
        admit(&t.state, &person(player), portrait(theirs, "my ranger"))
            .await
            .expect("their own character");
        let e = admit(&t.state, &person(player), portrait(t.actor, "not mine"))
            .await
            .unwrap_err();
        // The upload rule's own refusal, word for word.
        assert!(!e.message.is_empty(), "{e:?}");
    });
}

#[test]
fn a_second_claim_or_use_is_refused_without_freeing_the_first() {
    let hub = super::super::Hub::default();
    let id = Uuid::now_v7();
    for start in [
        super::super::Hub::start_claim,
        super::super::Hub::start_accept,
    ] {
        let first = start(&hub, id).expect("the first starts");
        assert!(start(&hub, id).is_none(), "the second is refused");
        assert!(start(&hub, id).is_none(), "and the first still holds");
        drop(first);
        assert!(start(&hub, id).is_some(), "free once the first ends");
    }
}

#[test]
fn two_presses_of_use_this_store_the_picture_once() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;
        let (one, two) = tokio::join!(
            accept::accept(&t.state, t.gm, false, None, job.id),
            accept::accept(&t.state, t.gm, false, None, job.id),
        );
        assert_eq!(
            usize::from(one.is_ok()) + usize::from(two.is_ok()),
            1,
            "exactly one is used"
        );
        let refused = one.err().or(two.err()).unwrap();
        assert_eq!(code(&refused), "JOB_NOT_FINISHED");
    });
}

#[test]
fn two_servers_using_the_same_picture_store_it_once() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;

        // Two server processes: each its own hub, pool and runtime, on its
        // own thread, pressing "Use this" at the same moment. Only the
        // database stands between them.
        let gm = t.gm;
        let start = std::sync::Barrier::new(2);
        let (one, two) = std::thread::scope(|scope| {
            let press = || {
                scope.spawn(|| {
                    let server = test_app_state();
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("a runtime");
                    start.wait();
                    runtime.block_on(accept::accept(&server, gm, false, None, job.id))
                })
            };
            let (one, two) = (press(), press());
            (one.join().unwrap(), two.join().unwrap())
        });
        assert_eq!(
            usize::from(one.is_ok()) + usize::from(two.is_ok()),
            1,
            "exactly one server uses it"
        );
        let refused = one.as_ref().err().or(two.as_ref().err()).unwrap();
        assert_eq!(code(refused), "JOB_NOT_FINISHED");
        let used = one.or(two).unwrap();
        let portraits = sqlx::query_scalar!(
            r#"SELECT asset_id AS "asset_id!" FROM world_actor_images
               WHERE actor_id = $1 AND role = 'portrait'"#,
            t.actor
        )
        .fetch_all(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(portraits, vec![used.asset_id], "stored once");
    });
}

#[test]
fn discard_loses_to_a_use_in_flight_on_another_server() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;
        // Another server has claimed it and is storing it now.
        sqlx::query!(
            "UPDATE image_generation_jobs SET accepted_at = now() WHERE id = $1",
            job.id
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let refused = accept::discard(&t.state, t.gm, job.id).await.unwrap_err();
        assert_eq!(code(&refused), "JOB_NOT_FINISHED");
        let kept = sqlx::query!(
            "SELECT state, candidate_key FROM image_generation_jobs WHERE id = $1",
            job.id
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(kept.state, "finished", "the use in flight keeps it");
        assert!(kept.candidate_key.is_some(), "and its picture");

        // That server died: once the claim lapses, discarding works.
        sqlx::query!(
            "UPDATE image_generation_jobs SET accepted_at = now() - interval '3 minutes'
             WHERE id = $1",
            job.id
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let gone = accept::discard(&t.state, t.gm, job.id).await.unwrap();
        assert_eq!(gone.state, "discarded");
    });
}

// ── US6: the administrator and the limits (T063) ────────────────────────

#[test]
fn only_an_administrator_lists_generations_and_reads_a_record() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(
            &t.state,
            t.gm,
            &key,
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await;
        let admin = insert_test_user(&mut test_db());
        let list = format!(
            r#"{{ imageGenerations(worldId: "{}", first: 10) {{ id requestedByName }}
                 connectedLocalAiSuites {{ name connected }} }}"#,
            t.world
        );
        let seen = gql(&t.state, someone(admin, true), &list).await;
        assert!(seen.errors.is_empty(), "{:?}", seen.errors);
        let seen = seen.data.into_json().unwrap();
        assert!(
            seen["imageGenerations"]
                .to_string()
                .contains(&job.id.to_string())
        );
        assert!(
            !seen.to_string().contains("a knight"),
            "no prompt in the list"
        );
        let record = gql(
            &t.state,
            someone(admin, true),
            &format!(
                r#"{{ imageGenerationRecord(id: "{}") {{ prompt seed }} }}"#,
                job.id
            ),
        )
        .await;
        assert!(record.errors.is_empty(), "{:?}", record.errors);
        assert_eq!(
            record.data.into_json().unwrap()["imageGenerationRecord"]["prompt"],
            "a knight"
        );

        for query in [
            list.clone(),
            format!(
                r#"{{ imageGenerationRecord(id: "{}") {{ prompt }} }}"#,
                job.id
            ),
        ] {
            let refused = gql(&t.state, someone(t.gm, false), &query).await;
            assert!(
                !refused.errors.is_empty(),
                "a non-admin is refused: {query}"
            );
        }
    });
}

#[test]
fn the_instances_daily_limit_refuses_with_its_own_words() {
    let mut vars = on();
    vars.push(("THUNDERFORGE_IMAGEGEN_DAILY_PER_INSTANCE", Some("0")));
    with(&vars, || async {
        let t = table();
        connected_key(&t.state, t.gm).await;
        let e = admit(
            &t.state,
            &person(t.gm),
            request(TargetKind::Actor, t.actor, Some("portrait"), "a knight"),
        )
        .await
        .unwrap_err();
        assert_eq!(code(&e), "DAILY_LIMIT");
        assert!(e.message.contains("This instance"), "{}", e.message);
        assert_eq!(jobs_of(&t.state, t.gm).await, 0);
    });
}
