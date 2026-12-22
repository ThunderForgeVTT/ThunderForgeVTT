//! Spec 125 T058 (US6, FR-040): sharing is the facility's, not image
//! generation's. A test-only kind, `test_echo` (registered in `kinds.rs`
//! under `cfg(test)`, its subjects `shared_requests` rows alone), goes
//! through the same share, admission, cap, approval, pause and stop code;
//! a kind that does not opt in is refused on every path. A child of
//! `sharing::tests`, for its helpers.

use serde_json::json;

use super::*;
use crate::image_generation::tests::mcp::{connect, tool};
use crate::mcp::grant::Perspective;
use crate::sharing::kinds::TEST_ECHO;
use crate::sharing::rules::Ask;
use crate::sharing::{Rules, RunMode, ShareRequest, Targets};

fn rules(run_mode: RunMode, cap: Option<i32>) -> Rules {
    Rules {
        run_mode,
        daily_cap: cap,
        targets: Targets::WhatTheyMayChange,
        sharer_first: true,
    }
}

const ASK: Ask<'static> = Ask {
    target_kind: "echo",
    role: None,
    claimed_by_asker: false,
};

#[test]
fn a_declared_kind_goes_through_every_rule_with_no_change_to_sharing() {
    with(&sharing_on(), || async {
        let c = player_cast().await;
        let state = &c.t.state;
        // The echo kind's connection is its owner's own id.
        let share = crate::sharing::share(
            state,
            c.sharer,
            ShareRequest {
                kind: TEST_ECHO,
                connection_id: c.sharer,
                world_id: c.t.world,
                rules: rules(RunMode::AtOnce, Some(1)),
            },
        )
        .await
        .unwrap();
        assert_eq!(share.kind, TEST_ECHO);
        // Someone else's "connection" reads as none.
        let refused = crate::sharing::share(
            state,
            c.b,
            ShareRequest {
                kind: TEST_ECHO,
                connection_id: c.sharer,
                world_id: c.t.world,
                rules: rules(RunMode::AtOnce, None),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused), "NOT_FOUND");

        use crate::sharing::admission::admit_request;
        // Admitted at once, then capped (1 a day).
        let first = admit_request(state, c.b, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap();
        assert_eq!(first.approval, "not_needed");
        let capped = admit_request(state, c.b, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap_err();
        assert_eq!(code(&capped), "SHARE_DAILY_CAP");

        // Approval: the sharer decides, generically.
        crate::sharing::update(
            state,
            c.sharer,
            share.id,
            Some(rules(RunMode::WaitsForApproval, None)),
            None,
        )
        .await
        .unwrap();
        let (d, _) = member_with_character(&c, "Spec 125 echo").await;
        let waiting = admit_request(state, d, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap();
        assert_eq!(waiting.approval, "awaiting");
        assert_eq!(
            notices_of(state, c.sharer, "shared_request_waiting")
                .await
                .len(),
            1
        );
        let approved = crate::sharing::approval::approve(state, c.sharer, waiting.id)
            .await
            .unwrap();
        assert_eq!(approved.approval, "approved");

        // Paused: refused; resumed: admitted.
        crate::sharing::update(state, c.sharer, share.id, None, Some(true))
            .await
            .unwrap();
        let paused = admit_request(state, c.b, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap_err();
        assert_eq!(code(&paused), "SHARE_PAUSED");
        crate::sharing::update(state, c.sharer, share.id, None, Some(false))
            .await
            .unwrap();
        let declined = admit_request(state, c.b, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap();
        let declined =
            crate::sharing::approval::decline(state, c.sharer, declined.id, Some("no".into()))
                .await
                .unwrap();
        assert_eq!(declined.approval, "declined");
        assert!(!declined.counts);

        // Stopped: awaiting requests end with it.
        let last = admit_request(state, c.b, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap();
        assert!(
            crate::sharing::stop(state, c.sharer, share.id, false)
                .await
                .unwrap()
        );
        assert_eq!(approval_of(state, last.id).await, ("stopped".into(), false));
        let gone = admit_request(state, c.b, share.id, c.t.world, TEST_ECHO, &ASK)
            .await
            .unwrap_err();
        assert_eq!(code(&gone), "NOT_FOUND");
    });
}

#[test]
fn a_kind_that_does_not_opt_in_is_refused_on_every_path() {
    with(&sharing_on(), || async {
        let c = cast().await;
        // The facility's own entry point.
        let refused = crate::sharing::share(
            &c.t.state,
            c.sharer,
            ShareRequest {
                kind: "dndbeyond",
                connection_id: c.ka,
                world_id: c.t.world,
                rules: rules(RunMode::AtOnce, None),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused), "NOT_SHAREABLE");
        // GraphQL names only the kinds that opt in.
        let doc = format!(
            r#"mutation {{ shareConnection(input: {{ kind: DNDBEYOND, connectionId: "{}",
                 worldId: "{}", rules: {{ runMode: AT_ONCE, dailyCap: null,
                 targets: OWN_CHARACTERS, sharerFirst: true }} }}) {{ id }} }}"#,
            c.ka, c.t.world
        );
        assert!(!gql(&c.t.state, c.sharer, &doc).await.errors.is_empty());
        let kinds = data(
            gql(
                &c.t.state,
                c.sharer,
                r#"{ __type(name: "ShareableKind") { enumValues { name } } }"#,
            )
            .await,
        );
        assert_eq!(
            kinds["__type"]["enumValues"],
            json!([{ "name": "LOCAL_AI" }])
        );
        // And the assistant, which builds on the same schema.
        let grant = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.sharer,
                c.t.world,
                "world:read images:share",
                Perspective::GameMaster,
                None,
            )
            .await
        };
        let args = json!({ "input": { "kind": "DNDBEYOND", "connectionId": c.ka,
            "worldId": c.t.world, "rules": { "runMode": "AT_ONCE", "dailyCap": null,
            "targets": "OWN_CHARACTERS", "sharerFirst": true } } });
        assert!(
            tool(&c.t.state, &grant, "shareConnection", args)
                .await
                .is_err()
        );
        assert!(crate::sharing::kinds::kind("dndbeyond").is_none());
    });
}
