//! Spec 125 T036 (US2; contracts/sharing-paths.md C10, P4, P9): a request
//! through a share that waits for the sharer's approval. A child of
//! `sharing::tests`, for its helpers.

use serde_json::json;
use uuid::Uuid;

use super::*;

const PENDING: &str = "{ pendingSharedRequests { id world { id name } askerName
    target { kind id role } targetLabel prompt negativePrompt createdAt lapsesAt } }";

fn approve_doc(request: Uuid) -> String {
    format!(
        r#"mutation {{ approveSharedRequest(sharedRequestId: "{request}") {{
             id approval state }} }}"#
    )
}

fn decline_doc(request: Uuid, reason: &str) -> String {
    format!(
        r#"mutation {{ declineSharedRequest(sharedRequestId: "{request}",
             reason: "{reason}") {{ id approval state }} }}"#
    )
}

fn update_doc(share: Uuid, run_mode: &str) -> String {
    format!(
        r#"mutation {{ updateConnectionShare(shareId: "{share}", rules: {{
             runMode: {run_mode}, dailyCap: null, targets: OWN_CHARACTERS,
             sharerFirst: true }}) {{ id rules {{ runMode }} paused }} }}"#
    )
}

#[test]
fn an_awaiting_request_waits_tells_the_sharer_and_is_never_claimed() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let asked = data(
            gql(
                &c.t.state,
                c.b,
                &generate_doc(c.t.actor, share, "a knight of the north"),
            )
            .await,
        );
        assert_eq!(
            asked["generateImage"]["sharedRequest"]["approval"],
            json!("AWAITING"),
            "{asked}"
        );
        let job: Uuid = asked["generateImage"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let request = request_of(&c.t.state, job).await;
        assert_eq!(
            approval_of(&c.t.state, request).await,
            ("awaiting".into(), true)
        );

        // A is told.
        let told = notices_of(&c.t.state, c.t.gm, "shared_request_waiting").await;
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].0["sharedRequestId"], json!(request));
        assert_eq!(told[0].0["worldId"], json!(c.t.world));
        assert!(told[0].1["askerName"].as_str().is_some(), "{told:?}");
        assert!(told[0].1["worldName"].as_str().is_some(), "{told:?}");

        // It counts toward B's in-flight limit (1).
        let again = gql(&c.t.state, c.b, &generate_doc(c.t.actor, share, "again")).await;
        assert_eq!(error_code(&again), "ALREADY_GENERATING");

        // C10: the shared key hands nothing while it awaits, and the sweep
        // leaves it alone.
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, None);
        sqlx::query!(
            "UPDATE image_generation_jobs SET queued_at = now() - interval '2 hours',
                    created_at = now() - interval '2 hours' WHERE id = $1",
            job
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        crate::image_generation::sweep::run_once(&c.t.state)
            .await
            .unwrap();
        assert_eq!(load(&c.t.state, job).await.state, jobs::WAITING);

        // P9: A sees the prompt while it awaits them.
        let pending = data(gql(&c.t.state, c.t.gm, PENDING).await);
        let listed = &pending["pendingSharedRequests"];
        assert_eq!(listed.as_array().unwrap().len(), 1, "{pending}");
        assert_eq!(listed[0]["id"], json!(request));
        assert_eq!(listed[0]["prompt"], json!("a knight of the north"));
        assert_eq!(listed[0]["target"]["id"], json!(c.t.actor));
        assert_eq!(listed[0]["world"]["id"], json!(c.t.world));

        // Approving queues it afresh and the key takes it.
        let before = load(&c.t.state, job).await.queued_at;
        let approved = data(gql(&c.t.state, c.t.gm, &approve_doc(request)).await);
        assert_eq!(
            approved["approveSharedRequest"]["approval"],
            json!("APPROVED")
        );
        assert!(load(&c.t.state, job).await.queued_at > before);
        let pending = data(gql(&c.t.state, c.t.gm, PENDING).await);
        assert_eq!(
            pending["pendingSharedRequests"],
            json!([]),
            "no prompt once decided"
        );
        assert_eq!(claim_with(&c.t.state, &c.ka_secret).await, Some(job));

        // Decided once: deciding again reads as no such request.
        let twice = gql(&c.t.state, c.t.gm, &approve_doc(request)).await;
        assert_eq!(error_code(&twice), "NOT_FOUND");
    });
}

#[test]
fn declining_ends_the_job_with_the_reason_and_counts_against_nothing() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", Some(1), "OWN_CHARACTERS", true).await;
        let job = ask(&c, share, "a knight").await;
        let request = request_of(&c.t.state, job).await;
        let long = "x".repeat(301);
        let too_long = gql(&c.t.state, c.t.gm, &decline_doc(request, &long)).await;
        assert_eq!(error_code(&too_long), "REASON_TOO_LONG");
        let declined = data(
            gql(
                &c.t.state,
                c.t.gm,
                &decline_doc(request, "Not tonight, sorry"),
            )
            .await,
        );
        assert_eq!(
            declined["declineSharedRequest"]["approval"],
            json!("DECLINED")
        );
        let row = load(&c.t.state, job).await;
        assert_eq!(row.state, jobs::DECLINED);
        assert_eq!(row.reason_code.as_deref(), Some("declined"));
        assert_eq!(row.reason_message.as_deref(), Some("Not tonight, sorry"));
        assert_eq!(
            approval_of(&c.t.state, request).await,
            ("declined".into(), false)
        );
        // B sees it, with the reason, on the job.
        let seen = data(
            gql(
                &c.t.state,
                c.b,
                &format!(
                    r#"{{ imageGenerationJob(id: "{job}") {{ state
                         sharedRequest {{ approval declineReason }} }} }}"#
                ),
            )
            .await,
        );
        assert_eq!(seen["imageGenerationJob"]["state"], json!("DECLINED"));
        assert_eq!(
            seen["imageGenerationJob"]["sharedRequest"]["declineReason"],
            json!("Not tonight, sorry")
        );
        // Counted against no limit: the cap of 1 still admits B's next.
        ask(&c, share, "a second knight").await;
    });
}

#[test]
fn a_request_awaiting_a_day_lapses_and_a_mode_change_leaves_it_waiting() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let job = ask(&c, share, "a knight").await;
        let request = request_of(&c.t.state, job).await;
        // US2-4: switching to at once leaves it awaiting A's decision.
        let changed = data(gql(&c.t.state, c.t.gm, &update_doc(share, "AT_ONCE")).await);
        assert_eq!(
            changed["updateConnectionShare"]["rules"]["runMode"],
            json!("AT_ONCE")
        );
        assert_eq!(approval_of(&c.t.state, request).await.0, "awaiting");
        // A day later it lapses, counting against nothing.
        sqlx::query!(
            "UPDATE shared_requests SET created_at = now() - interval '25 hours' WHERE id = $1",
            request
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        crate::image_generation::sweep::run_once(&c.t.state)
            .await
            .unwrap();
        let row = load(&c.t.state, job).await;
        assert_eq!(row.state, jobs::LAPSED);
        assert_eq!(row.reason_code.as_deref(), Some("lapsed"));
        assert!(
            !sqlx::query_scalar!(
                "SELECT counts_against_limit FROM image_generation_jobs WHERE id = $1",
                job
            )
            .fetch_one(&c.t.state.pg)
            .await
            .unwrap()
        );
        assert_eq!(
            approval_of(&c.t.state, request).await,
            ("lapsed".into(), false)
        );
        // New requests now run at once.
        let next = data(gql(&c.t.state, c.b, &generate_doc(c.t.actor, share, "next")).await);
        assert_eq!(
            next["generateImage"]["sharedRequest"]["approval"],
            json!("NOT_NEEDED")
        );
    });
}

#[test]
fn no_one_but_the_sharer_changes_or_decides() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let job = ask(&c, share, "a knight").await;
        let request = request_of(&c.t.state, job).await;
        // G2: another Game Master of W; B: the asker.
        let g2 = {
            let mut db = test_db();
            let g2 = insert_test_user(&mut db);
            insert_test_world_member(&mut db, c.t.world, g2, "GM");
            g2
        };
        let random = Uuid::now_v7();
        for who in [c.b, g2] {
            for (theirs, nothing) in [
                (approve_doc(request), approve_doc(random)),
                (decline_doc(request, "no"), decline_doc(random, "no")),
                (update_doc(share, "AT_ONCE"), update_doc(random, "AT_ONCE")),
            ] {
                let theirs_r = gql(&c.t.state, who, &theirs).await;
                let nothing_r = gql(&c.t.state, who, &nothing).await;
                let id = if theirs.contains(&share.to_string()) {
                    share
                } else {
                    request
                };
                assert_eq!(
                    answer(&theirs_r, id),
                    answer(&nothing_r, random),
                    "{theirs}"
                );
                assert_eq!(error_code(&theirs_r), "NOT_FOUND");
            }
            assert_eq!(
                refusals(&c.t.state, who).await,
                vec![
                    "graphql.approveSharedRequest",
                    "graphql.approveSharedRequest",
                    "graphql.declineSharedRequest",
                    "graphql.declineSharedRequest",
                    "graphql.updateConnectionShare",
                    "graphql.updateConnectionShare",
                ]
            );
            let pending = data(gql(&c.t.state, who, PENDING).await);
            assert_eq!(pending["pendingSharedRequests"], json!([]), "P3");
        }
        assert_eq!(approval_of(&c.t.state, request).await.0, "awaiting");
    });
}
