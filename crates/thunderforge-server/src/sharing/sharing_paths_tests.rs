//! Spec 125 T020 (contracts/sharing-paths.md P1–P3, P6–P10): every path but
//! the claim stays requester-only. The sharer reaches a shared job only
//! through the sharer's own lists, which carry no prompt and no picture.
//! A child of `sharing::tests`, for its helpers.

use futures_util::StreamExt as _;
use serde_json::json;
use uuid::Uuid;

use super::*;
use crate::image_generation::graphql::job_updates;
use crate::image_generation::tests::mcp::{SCOPES, connect, tool};
use crate::mcp::grant::Perspective;

/// The probes anyone may send for a job, as GraphQL documents.
fn probes(id: Uuid) -> Vec<(&'static str, String)> {
    vec![
        (
            "imageGenerationJob",
            format!(r#"{{ imageGenerationJob(id: "{id}") {{ id state }} }}"#),
        ),
        (
            "cancelImageGeneration",
            format!(r#"mutation {{ cancelImageGeneration(jobId: "{id}") {{ id }} }}"#),
        ),
        (
            "discardGeneratedImage",
            format!(r#"mutation {{ discardGeneratedImage(jobId: "{id}") {{ id }} }}"#),
        ),
        (
            "acceptGeneratedImage",
            format!(r#"mutation {{ acceptGeneratedImage(jobId: "{id}") {{ assetId }} }}"#),
        ),
        (
            "imageCandidateLink",
            format!(r#"mutation {{ imageCandidateLink(jobId: "{id}") {{ url }} }}"#),
        ),
    ]
}

/// B's shared job, made on A's generator and waiting for B to use it.
async fn finished_shared(c: &Cast) -> Uuid {
    let share = shared(c).await;
    let job = ask(c, share, "a knight of the north").await;
    make(&c.t.state, &c.ka_secret, job).await;
    assert_eq!(load(&c.t.state, job).await.state, jobs::FINISHED);
    job
}

#[test]
fn the_sharer_reaches_a_shared_job_only_through_the_sharers_lists() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let job = finished_shared(&c).await;
        let random = Uuid::now_v7();
        let before = refusals(&c.t.state, c.t.gm).await.len();
        for ((name, theirs), (_, nothing)) in probes(job).into_iter().zip(probes(random)) {
            let theirs = gql(&c.t.state, c.t.gm, &theirs).await;
            let nothing = gql(&c.t.state, c.t.gm, &nothing).await;
            assert_eq!(
                answer(&theirs, job),
                answer(&nothing, random),
                "{name}: the sharer must read B's job as no job"
            );
        }
        let theirs = Box::pin(job_updates(c.t.state.clone(), c.t.gm, job))
            .next()
            .await
            .unwrap();
        let nothing = Box::pin(job_updates(c.t.state.clone(), c.t.gm, random))
            .next()
            .await
            .unwrap();
        assert_eq!(theirs.unwrap_err().message, nothing.unwrap_err().message);
        assert!(refusals(&c.t.state, c.t.gm).await.len() >= before + 12);
        // B's job is as it was, and B uses it.
        let row = load(&c.t.state, job).await;
        assert_eq!(row.state, jobs::FINISHED);
        let used = gql(
            &c.t.state,
            c.b,
            &format!(r#"mutation {{ acceptGeneratedImage(jobId: "{job}") {{ assetId }} }}"#),
        )
        .await;
        assert!(used.errors.is_empty(), "{:?}", used.errors);
    });
}

#[test]
fn the_sharers_assistant_gets_the_unknown_id_answer() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let job = finished_shared(&c).await;
        let grant = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.t.gm,
                c.t.world,
                SCOPES,
                Perspective::GameMaster,
                None,
            )
            .await
        };
        let random = Uuid::now_v7();
        let theirs = tool(
            &c.t.state,
            &grant,
            "imageGenerationJob",
            json!({ "id": job }),
        )
        .await
        .unwrap_err();
        let nothing = tool(
            &c.t.state,
            &grant,
            "imageGenerationJob",
            json!({ "id": random }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            theirs.replace(&job.to_string(), "<id>"),
            nothing.replace(&random.to_string(), "<id>")
        );
    });
}

#[test]
fn shares_list_only_the_callers() {
    with(&sharing_on(), || async {
        let c = cast().await;
        shared(&c).await;
        let doc = "{ myConnectionShares { id } }";
        for who in [c.b, insert_test_user(&mut test_db())] {
            let seen = data(gql(&c.t.state, who, doc).await);
            assert_eq!(seen["myConnectionShares"], json!([]), "{seen}");
        }
        let mine = data(gql(&c.t.state, c.t.gm, doc).await);
        assert_eq!(mine["myConnectionShares"].as_array().unwrap().len(), 1);
    });
}

#[test]
fn no_one_shares_a_connection_that_is_not_theirs() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let random = Uuid::now_v7();
        let theirs = gql(&c.t.state, c.b, &share_doc(c.ka, c.t.world, "AT_ONCE")).await;
        let nothing = gql(&c.t.state, c.b, &share_doc(random, c.t.world, "AT_ONCE")).await;
        assert_eq!(
            answer(&theirs, c.ka),
            ("No such generator".to_owned(), "\"NOT_FOUND\"".to_owned())
        );
        assert_eq!(answer(&theirs, c.ka), answer(&nothing, random));
        assert_eq!(
            refusals(&c.t.state, c.b).await,
            vec!["graphql.shareConnection", "graphql.shareConnection"]
        );
        // A revoked key of one's own reads the same.
        {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            crate::image_generation::worker_keys::revoke(&mut conn, c.t.gm, c.ka)
                .await
                .unwrap()
                .unwrap();
        }
        let revoked = gql(&c.t.state, c.t.gm, &share_doc(c.ka, c.t.world, "AT_ONCE")).await;
        assert_eq!(answer(&revoked, c.ka), answer(&nothing, random));
    });
}

#[test]
fn only_a_declared_kind_and_only_a_members_world() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let refused = crate::sharing::share(
            &c.t.state,
            c.t.gm,
            crate::sharing::ShareRequest {
                kind: "dndbeyond",
                connection_id: c.ka,
                world_id: c.t.world,
                rules: crate::sharing::Rules {
                    run_mode: crate::sharing::RunMode::AtOnce,
                    daily_cap: None,
                    targets: crate::sharing::Targets::OwnCharacters,
                    sharer_first: true,
                },
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused), "NOT_SHAREABLE");
    });
}

#[test]
fn a_worlds_shares_are_seen_by_its_members_only() {
    with(&sharing_on(), || async {
        let c = cast().await;
        shared(&c).await;
        let cee = insert_test_user(&mut test_db());
        let doc = format!(
            r#"{{ worldConnectionShares(worldId: "{}") {{ shares {{ id }} }} }}"#,
            c.t.world
        );
        let refused = gql(&c.t.state, cee, &doc).await;
        assert_eq!(error_code(&refused), "FORBIDDEN");
        assert_eq!(
            refused.errors[0].message,
            "You do not have access to this world"
        );
    });
}

#[test]
fn the_sharer_sees_no_prompt_or_picture_in_their_lists() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let job = finished_shared(&c).await;
        let seen = gql(
            &c.t.state,
            c.t.gm,
            "{ myConnectionShares { recentRequests { id askerName targetKind state approval } } }",
        )
        .await;
        let seen = data(seen);
        let requests = &seen["myConnectionShares"][0]["recentRequests"];
        assert_eq!(requests.as_array().unwrap().len(), 1, "{seen}");
        assert_eq!(requests[0]["targetKind"], json!("ACTOR"));
        assert_eq!(requests[0]["state"], json!("FINISHED"));
        assert_eq!(requests[0]["approval"], json!("NOT_NEEDED"));
        let text = seen.to_string();
        assert!(!text.contains("a knight of the north"), "no prompt: {text}");
        assert!(
            !text.contains(&job.to_string()),
            "no job, so no picture: {text}"
        );
        // The type itself has nowhere a prompt or a picture could go.
        let fields = data(
            gql(
                &c.t.state,
                c.t.gm,
                r#"{ __type(name: "SharedRequestSummary") { fields { name } } }"#,
            )
            .await,
        );
        let names: Vec<String> = fields["__type"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "id",
                "askerName",
                "targetKind",
                "state",
                "approval",
                "createdAt"
            ]
        );
    });
}

#[test]
fn a_shared_pictures_record_names_the_asker_and_the_sharer() {
    with(&sharing_on(), || async {
        let c = cast().await;
        let job = finished_shared(&c).await;
        let used = gql(
            &c.t.state,
            c.b,
            &format!(r#"mutation {{ acceptGeneratedImage(jobId: "{job}") {{ assetId }} }}"#),
        )
        .await;
        assert!(used.errors.is_empty(), "{:?}", used.errors);
        let query = format!(
            r#"{{ actorImages(actorId: "{}") {{ role generation {{
                 requestedByName requestedBy {{ id }} sharedBy workerName modelLabel }} }} }}"#,
            c.t.actor
        );
        let record = |seen: serde_json::Value| {
            seen["actorImages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["role"] == "portrait")
                .unwrap()["generation"]
                .clone()
        };
        let sharer = sqlx::query_scalar!(
            "SELECT sharer_name FROM connection_shares WHERE world_id = $1",
            c.t.world
        )
        .fetch_one(&c.t.state.pg)
        .await
        .unwrap();
        // B, who asked.
        let by_b = record(data(gql(&c.t.state, c.b, &query).await));
        assert_eq!(by_b["requestedBy"]["id"], json!(c.b));
        assert_eq!(by_b["sharedBy"], json!(sharer));
        assert_eq!(
            by_b["workerName"],
            serde_json::Value::Null,
            "not B's machine"
        );
        // A, the sharer (here also the Game Master, who may edit it).
        let by_a = record(data(gql(&c.t.state, c.t.gm, &query).await));
        assert_eq!(by_a["sharedBy"], json!(sharer));
        assert_eq!(by_a["workerName"], json!("desktop"), "A's own machine");
    });
}
