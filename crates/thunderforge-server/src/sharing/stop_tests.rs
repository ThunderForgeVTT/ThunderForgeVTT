//! Spec 125 T049 (US4; contracts/sharing-paths.md C5–C8): pausing and
//! every way a share ends. A child of `sharing::tests`, for its helpers.

use axum::http::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::*;

const STOPPED: &str = "Sharing of this generator stopped before it got to your picture.";

fn roomy() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = sharing_on();
    vars.retain(|(k, _)| *k != "THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER");
    vars.push(("THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER", Some("4")));
    vars
}

fn pause_doc(share: Uuid, paused: bool) -> String {
    format!(
        r#"mutation {{ updateConnectionShare(shareId: "{share}", paused: {paused}) {{
             id paused }} }}"#
    )
}

fn stop_doc(share: Uuid) -> String {
    format!(r#"mutation {{ stopConnectionShare(shareId: "{share}") }}"#)
}

async fn share_row(state: &AppState, share: Uuid) -> (Option<String>, bool) {
    let row = sqlx::query!(
        "SELECT ended_reason, ended_at IS NOT NULL AS \"ended!\" FROM connection_shares
         WHERE id = $1",
        share
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    (row.ended_reason, row.ended)
}

fn assert_stopped(row: &jobs::JobRow) {
    assert_eq!(row.state, jobs::INTERRUPTED, "{row:?}");
    assert_eq!(row.reason_code.as_deref(), Some("sharing_stopped"));
    assert_eq!(row.reason_message.as_deref(), Some(STOPPED));
}

#[test]
fn a_share_stopped_while_its_claim_waits_hands_out_nothing() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared(&c).await;
        // One of B's pictures is being made; another waits.
        let running = ask(&c, share, "the first").await;
        let (status, body) = call(
            &c.t.state,
            "POST",
            "/local-ai/claim",
            Some(&c.ka_secret),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["job"]["id"], json!(running));
        let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
        let queued = ask(&c, share, "the second").await;

        let stopped = data(gql(&c.t.state, c.sharer, &stop_doc(share)).await);
        assert_eq!(stopped["stopConnectionShare"], json!(true));
        assert_eq!(
            share_row(&c.t.state, share).await,
            (Some("stopped".into()), true)
        );
        assert_stopped(&load(&c.t.state, queued).await);
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, None);
        // The world no longer lists it.
        let seen = data(
            gql(
                &c.t.state,
                c.b,
                &format!(
                    r#"{{ worldConnectionShares(worldId: "{}") {{ shares {{ id }} }} }}"#,
                    c.t.world
                ),
            )
            .await,
        );
        assert_eq!(seen["worldConnectionShares"]["shares"], json!([]));

        // The running one finishes, and B can still use it.
        let (status, body) = put_picture(
            &c.t.state,
            &url,
            "image/png",
            crate::test_support::tiny_png_bytes(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let used = gql(
            &c.t.state,
            c.b,
            &format!(r#"mutation {{ acceptGeneratedImage(jobId: "{running}") {{ assetId }} }}"#),
        )
        .await;
        assert!(used.errors.is_empty(), "{:?}", used.errors);
    });
}

#[test]
fn pausing_refuses_new_requests_and_runs_the_queued() {
    with(&roomy(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let approved = ask(&c, share, "approved first").await;
        let request = request_of(&c.t.state, approved).await;
        data(
            gql(
                &c.t.state,
                c.sharer,
                &format!(
                    r#"mutation {{ approveSharedRequest(sharedRequestId: "{request}") {{ id }} }}"#
                ),
            )
            .await,
        );
        let awaiting = ask(&c, share, "still awaiting").await;

        let paused = data(gql(&c.t.state, c.sharer, &pause_doc(share, true)).await);
        assert_eq!(paused["updateConnectionShare"]["paused"], json!(true));
        let refused = gql(&c.t.state, c.b, &generate_doc(c.t.actor, share, "new")).await;
        assert_eq!(error_code(&refused), "SHARE_PAUSED");
        assert_eq!(
            refusals(&c.t.state, c.b).await.last().map(String::as_str),
            Some("share.paused")
        );
        // Owner, 2026-12-22: Generate stays offered while the share is
        // paused, and the share reads as paused, so the dialog can say so.
        let status = data(
            gql(
                &c.t.state,
                c.b,
                &format!(
                    r#"{{ imageGenerationStatus(worldId: "{}") {{ available generators {{ shareId state }} }} }}"#,
                    c.t.world
                ),
            )
            .await,
        );
        assert_eq!(status["imageGenerationStatus"]["available"], json!(true));
        assert!(
            status["imageGenerationStatus"]["generators"]
                .as_array()
                .unwrap()
                .iter()
                .any(|g| g["shareId"] == json!(share) && g["state"] == json!("PAUSED")),
            "{status}"
        );
        // The queued one runs; the awaiting one keeps waiting.
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(approved));
        let awaiting_request = request_of(&c.t.state, awaiting).await;
        assert_eq!(
            approval_of(&c.t.state, awaiting_request).await.0,
            "awaiting"
        );

        data(gql(&c.t.state, c.sharer, &pause_doc(share, false)).await);
        ask(&c, share, "after resuming").await;
    });
}

/// A player shares `Ka` with W, and B has one request queued on it.
async fn queued_on_player_share() -> (Cast, Uuid, Uuid) {
    let c = player_cast().await;
    let share = shared(&c).await;
    let job = ask(&c, share, "queued").await;
    (c, share, job)
}

#[test]
fn revoking_disabling_or_deleting_ends_every_share() {
    with(&roomy(), || async {
        // A revokes Ka.
        let (c, share, job) = queued_on_player_share().await;
        {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            crate::image_generation::worker_keys::revoke(&mut conn, c.sharer, c.ka)
                .await
                .unwrap()
                .unwrap();
        }
        assert_eq!(
            share_row(&c.t.state, share).await,
            (Some("connection_revoked".into()), true)
        );
        assert_stopped(&load(&c.t.state, job).await);

        // A is disabled (spec 124 R7 revokes every key).
        let (c, share, job) = queued_on_player_share().await;
        {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            crate::image_generation::worker_keys::revoke_all_for(&mut conn, c.sharer, "disabled")
                .await
                .unwrap();
        }
        assert_eq!(
            share_row(&c.t.state, share).await,
            (Some("connection_revoked".into()), true)
        );
        assert_stopped(&load(&c.t.state, job).await);

        // A deletes the account.
        let (c, share, job) = queued_on_player_share().await;
        crate::users::delete_user_data_owned(&c.t.state, c.sharer)
            .await
            .unwrap();
        let (reason, ended) = share_row(&c.t.state, share).await;
        assert!(ended);
        assert!(
            matches!(
                reason.as_deref(),
                Some("connection_revoked") | Some("sharer_left")
            ),
            "{reason:?}"
        );
        assert_stopped(&load(&c.t.state, job).await);
    });
}

#[test]
fn a_sharer_leaving_the_world_ends_its_share() {
    with(&roomy(), || async {
        // A leaves.
        let (c, share, job) = queued_on_player_share().await;
        sqlx::query!(
            "DELETE FROM world_members WHERE world_id = $1 AND user_id = $2",
            c.t.world,
            c.sharer
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        assert_eq!(
            share_row(&c.t.state, share).await,
            (Some("sharer_left".into()), true)
        );
        assert_stopped(&load(&c.t.state, job).await);

        // The Game Master removes A.
        let (c, share, job) = queued_on_player_share().await;
        crate::graphql::mutations_invites::remove_member_impl(
            &c.t.state, c.t.gm, c.t.world, c.sharer,
        )
        .await
        .unwrap();
        assert_eq!(
            share_row(&c.t.state, share).await,
            (Some("sharer_left".into()), true)
        );
        assert_stopped(&load(&c.t.state, job).await);
    });
}

#[test]
fn a_live_share_without_its_sharer_cannot_be_left_behind() {
    with(&sharing_on(), || async {
        let t = table();
        let mut db = test_db();
        let a = insert_test_user(&mut db);
        // A share row no trigger will end: no key, and A is not a member.
        sqlx::query!(
            "INSERT INTO connection_shares
               (id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, targets)
             VALUES ($1, 'local_ai', $2, $3, $4, 'A', 'at_once', 'own_characters')",
            Uuid::now_v7(),
            Uuid::now_v7(),
            t.world,
            a
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let deleted = sqlx::query!("DELETE FROM users WHERE id = $1", a)
            .execute(&t.state.pg)
            .await;
        assert!(deleted.is_err(), "the CHECK must refuse: {deleted:?}");
    });
}
