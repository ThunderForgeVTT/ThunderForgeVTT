//! Spec 125 T053 (US5; contracts/sharing-paths.md C9, P5): the Game
//! Master's switch, and who may stop a share. A child of `sharing::tests`,
//! for its helpers.

use serde_json::json;
use uuid::Uuid;

use super::*;
use crate::image_generation::tests::mcp::{connect, schema, tool};
use crate::mcp::grant::Perspective;

fn switch_doc(world: Uuid, allowed: bool) -> String {
    format!(
        r#"mutation {{ setWorldConnectionSharing(worldId: "{world}", allowed: {allowed}) {{
             allowed shares {{ id }} }} }}"#
    )
}

fn stop_doc(share: Uuid) -> String {
    format!(r#"mutation {{ stopConnectionShare(shareId: "{share}") }}"#)
}

fn gm_stop_doc(share: Uuid) -> String {
    format!(r#"mutation {{ stopWorldConnectionShare(shareId: "{share}") }}"#)
}

async fn ended_reason(state: &AppState, share: Uuid) -> Option<String> {
    sqlx::query_scalar!(
        "SELECT ended_reason FROM connection_shares WHERE id = $1",
        share
    )
    .fetch_one(&state.pg)
    .await
    .unwrap()
}

#[test]
fn turning_sharing_off_ends_every_share_and_tells_the_sharers() {
    with(&sharing_on(), || async {
        let c = player_cast().await;
        let share = shared(&c).await;
        let job = ask(&c, share, "queued").await;

        // A player cannot turn it off.
        let refused = gql(&c.t.state, c.b, &switch_doc(c.t.world, false)).await;
        assert_eq!(error_code(&refused), "FORBIDDEN");

        let off = data(gql(&c.t.state, c.t.gm, &switch_doc(c.t.world, false)).await);
        assert_eq!(
            off["setWorldConnectionSharing"],
            json!({ "allowed": false, "shares": [] })
        );
        assert_eq!(
            ended_reason(&c.t.state, share).await.as_deref(),
            Some("sharing_turned_off")
        );
        let row = load(&c.t.state, job).await;
        assert_eq!(row.reason_code.as_deref(), Some("sharing_stopped"));
        let told = notices_of(&c.t.state, c.sharer, "share_stopped").await;
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].0["shareId"], json!(share));
        assert_eq!(told[0].0["worldId"], json!(c.t.world));
        assert_eq!(told[0].1["reason"], json!("sharing_turned_off"));
        assert!(told[0].1["worldName"].is_string());

        // New shares are refused while it is off, and allowed once on.
        let again = gql(&c.t.state, c.sharer, &share_doc(c.ka, c.t.world, "AT_ONCE")).await;
        assert_eq!(error_code(&again), "SHARING_OFF");
        let on = data(gql(&c.t.state, c.t.gm, &switch_doc(c.t.world, true)).await);
        assert_eq!(on["setWorldConnectionSharing"]["allowed"], json!(true));
        shared(&c).await;
    });
}

#[test]
fn the_game_master_stops_a_members_share_and_the_sharer_is_told() {
    with(&sharing_on(), || async {
        let c = player_cast().await;
        let share = shared(&c).await;
        let stopped = data(gql(&c.t.state, c.t.gm, &gm_stop_doc(share)).await);
        assert_eq!(stopped["stopWorldConnectionShare"], json!(true));
        assert_eq!(
            ended_reason(&c.t.state, share).await.as_deref(),
            Some("stopped_by_gm")
        );
        let told = notices_of(&c.t.state, c.sharer, "share_stopped").await;
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].1["reason"], json!("stopped_by_gm"));
    });
}

#[test]
fn only_the_sharer_or_the_game_master_stops_a_share() {
    with(&sharing_on(), || async {
        let c = player_cast().await;
        let share = shared(&c).await;
        let random = Uuid::now_v7();
        // B, either field.
        for (theirs, nothing) in [
            (stop_doc(share), stop_doc(random)),
            (gm_stop_doc(share), gm_stop_doc(random)),
        ] {
            let theirs = gql(&c.t.state, c.b, &theirs).await;
            let nothing = gql(&c.t.state, c.b, &nothing).await;
            assert_eq!(answer(&theirs, share), answer(&nothing, random));
            assert_eq!(error_code(&theirs), "NOT_FOUND");
        }
        assert_eq!(
            refusals(&c.t.state, c.b).await,
            vec![
                "graphql.stopConnectionShare",
                "graphql.stopConnectionShare",
                "graphql.stopWorldConnectionShare",
                "graphql.stopWorldConnectionShare",
            ]
        );
        // G, on the sharer's field.
        let theirs = gql(&c.t.state, c.t.gm, &stop_doc(share)).await;
        let nothing = gql(&c.t.state, c.t.gm, &stop_doc(random)).await;
        assert_eq!(answer(&theirs, share), answer(&nothing, random));
        assert_eq!(ended_reason(&c.t.state, share).await, None, "still live");

        // S: a stranger's assistant granted W (a member's, as a player).
        let (s, s_actor) = member_with_character(&c, "Spec 125 S").await;
        let grant = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                s,
                c.t.world,
                "world:read images:share connections:write",
                Perspective::Character,
                Some(s_actor),
            )
            .await
        };
        for name in ["stopConnectionShare", "stopWorldConnectionShare"] {
            let theirs = tool(&c.t.state, &grant, name, json!({ "shareId": share }))
                .await
                .unwrap_err();
            assert!(!theirs.is_empty(), "{name}");
        }
        assert_eq!(ended_reason(&c.t.state, share).await, None, "still live");

        // The sharer stops it.
        let stopped = data(gql(&c.t.state, c.sharer, &stop_doc(share)).await);
        assert_eq!(stopped["stopConnectionShare"], json!(true));
        assert_eq!(
            ended_reason(&c.t.state, share).await.as_deref(),
            Some("stopped")
        );
    });
}

#[test]
fn the_switch_through_an_assistant_needs_connections_write_and_a_game_master() {
    with(&sharing_on(), || async {
        let c = player_cast().await;
        let surface = crate::mcp::tools::McpSurface::from_sdl(&schema(&c.t.state).sdl()).unwrap();
        for name in ["setWorldConnectionSharing", "stopWorldConnectionShare"] {
            assert_eq!(
                surface.tool(name).expect("a tool").scope,
                "connections:write",
                "{name}"
            );
            assert!(
                crate::mcp::reach::GAME_MASTER_ONLY.contains(&name),
                "{name}"
            );
        }
        for name in [
            "updateConnectionShare",
            "stopConnectionShare",
            "pendingSharedRequests",
            "approveSharedRequest",
            "declineSharedRequest",
        ] {
            assert_eq!(
                surface.tool(name).expect("a tool").scope,
                "images:share",
                "{name}"
            );
        }
        let args = json!({ "worldId": c.t.world, "allowed": false });
        // A player's assistant is refused as not the Game Master's.
        let player = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.b,
                c.t.world,
                "world:read connections:write",
                Perspective::Character,
                Some(c.t.actor),
            )
            .await
        };
        assert!(
            tool(
                &c.t.state,
                &player,
                "setWorldConnectionSharing",
                args.clone()
            )
            .await
            .is_err()
        );
        let gm = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.t.gm,
                c.t.world,
                "world:read connections:write",
                Perspective::GameMaster,
                None,
            )
            .await
        };
        let off = tool(&c.t.state, &gm, "setWorldConnectionSharing", args)
            .await
            .unwrap();
        assert_eq!(off["setWorldConnectionSharing"]["allowed"], json!(false));
    });
}
