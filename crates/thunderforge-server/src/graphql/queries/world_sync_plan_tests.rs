//! Integration tests against a real Postgres (`DATABASE_URL`); no mocks.
//! Each test builds its own throwaway fixtures via `crate::test_support`.

use super::*;
use crate::test_support::pg::{
    TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

fn hex(byte: u8) -> String {
    Fingerprint::of_bytes(&[byte]).to_hex()
}

fn insert_asset(
    db: &mut TestDb,
    world_id: Uuid,
    scene_id: Option<Uuid>,
    owner_id: Uuid,
    content_hash: Option<&str>,
) -> Uuid {
    let asset_id = Uuid::now_v7();
    let content_hash = content_hash.map(str::to_string);
    db.run(move |c| {
        Box::pin(async move {
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO canvas_image_assets
                     (asset_id, world_id, scene_id, owner_user_id, storage_path,
                      original_format, width_px, height_px, byte_size, kind, created_by,
                      updated_by, created_at, updated_at, content_hash)
                 VALUES ($1, $2, $3, $4, $5, 'png', 16, 16, 1234, $6, $4, $4, $7, $7, $8)",
                asset_id,
                world_id,
                scene_id,
                owner_id,
                format!("test/{asset_id}.webp"),
                crate::db_types::CanvasImageAssetKindEnum::Pasted
                    as crate::db_types::CanvasImageAssetKindEnum,
                now,
                content_hash,
            )
            .execute(c)
            .await
            .expect("failed to insert test canvas image asset");
        })
    });
    asset_id
}

/// `insert_test_scene` hardcodes the scene name, and
/// `unique_scene_name_per_world` forbids a second one in the same world,
/// so tests needing two scenes insert them here.
///
/// `hidden` is explicit because the column defaults to **true** (spec 022:
/// scenes are hidden from players until the GM reveals them). A test that
/// leaves it to the default gets a scene no player can see, which reads
/// as this query hiding too much rather than as the fixture doing it.
fn insert_scene(db: &mut TestDb, world_id: Uuid, owner_id: Uuid, name: &str, hidden: bool) -> Uuid {
    let scene_id = Uuid::now_v7();
    let name = name.to_string();
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO scenes (scene_id, world_id, name, type, grid_size, grid_type,
                                     width, height, owner_id, hidden)
                 VALUES ($1, $2, $3, 'battlemap', 5, 'square', 100, 100, $4, $5)",
                scene_id,
                world_id,
                name,
                owner_id,
                hidden,
            )
            .execute(c)
            .await
            .expect("failed to insert test scene");
        })
    });
    scene_id
}

/// T023: the query is actually reachable on the schema, under the names
/// the contract specifies.
///
/// Worth a test rather than trusting the `MergedObject` list: the schema
/// is only ever built in `main`, so a registration mistake — or a
/// duplicate `SyncPlan`/`PlanItem` type name added later — surfaces as a
/// startup panic in production rather than a compile error here.
#[test]
fn the_query_is_registered_under_the_contracts_names() {
    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish();
    let sdl = schema.sdl();

    assert!(sdl.contains("worldSyncPlan("), "query must be on the root");
    assert!(sdl.contains("type SyncPlan {"));
    assert!(sdl.contains("type PlanItem {"));
    assert!(sdl.contains("input HeldItemInput {"));
    assert!(sdl.contains("canonicalVersion: Int!"));
    assert!(sdl.contains("peerAvailable: Boolean!"));
}

/// T040: a non-member must be refused in exactly the way every other
/// non-member access is refused — same message, same `FORBIDDEN` code —
/// so the response cannot be used to probe whether a world exists.
#[tokio::test]
async fn non_member_is_refused_identically_to_any_other_non_member_access() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_test_scene(&mut conn, world_id, owner_id);
    let stranger_id = insert_test_user(&mut conn);

    let err = world_sync_plan_impl(&state, stranger_id, false, world_id, vec![])
        .await
        .expect_err("a non-member must not receive a plan");

    assert!(matches!(err, WorldSyncPlanError::Forbidden));
    assert_eq!(err.to_string(), "user is not a member of this world");

    // The same shape as `uploadCanvasImage`'s refusal, which is what
    // "identically to any other non-member access" has to mean in
    // practice: message and extension code both.
    let gql = to_graphql_error(err);
    assert_eq!(gql.message, "user is not a member of this world");
    assert_eq!(
        gql.extensions
            .as_ref()
            .and_then(|ext| ext.get("code"))
            .map(|v| format!("{v:?}")),
        Some(format!(
            "{:?}",
            async_graphql::Value::from("FORBIDDEN".to_string())
        ))
    );
}

/// T040 (the disclosure half): a world that does not exist must produce
/// the byte-identical refusal a real-but-forbidden world produces.
/// Anything else turns this query into an existence oracle.
#[tokio::test]
async fn nonexistent_world_is_refused_identically_to_a_forbidden_one() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let real_world = insert_test_world(&mut conn, owner_id);
    let stranger_id = insert_test_user(&mut conn);

    let forbidden = world_sync_plan_impl(&state, stranger_id, false, real_world, vec![])
        .await
        .expect_err("existing world, non-member");
    let missing = world_sync_plan_impl(&state, stranger_id, false, Uuid::now_v7(), vec![])
        .await
        .expect_err("no such world");

    assert_eq!(forbidden.to_string(), missing.to_string());
    assert!(matches!(forbidden, WorldSyncPlanError::Forbidden));
    assert!(matches!(missing, WorldSyncPlanError::Forbidden));
}

/// T041: a client claiming an item it may not see must learn nothing
/// from the answer.
///
/// Note what "nothing" means here, because the contract doc's summary
/// table and `compute_plan` (already implemented and tested) do not read
/// the same way. `compute_plan` puts *any* held item that is not in the
/// authorized map into `evict` — a forbidden one and a deleted one
/// produce byte-identical entries. That is the disclosure guarantee the
/// shared crate actually implements, and it is a real one: the caller
/// cannot tell "you may not see this" from "this does not exist",
/// because both are the same three words on the wire. What must never
/// happen is the item appearing in `fetch`, which would hand over the
/// content itself.
///
/// The hidden scene here is the honest version of this test: the player
/// is a genuine member of the world, so only the per-object visibility
/// rule stands between them and the item.
#[tokio::test]
async fn a_claim_on_an_item_the_caller_may_not_see_reveals_nothing() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let visible_scene = insert_scene(&mut conn, world_id, owner_id, "Visible Scene", false);
    let hidden_scene = insert_scene(&mut conn, world_id, owner_id, "Hidden Scene", true);
    let hidden_asset = insert_asset(
        &mut conn,
        world_id,
        Some(hidden_scene),
        owner_id,
        Some(&hex(1)),
    );
    let player_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    // The player claims to hold the hidden scene's state, the hidden
    // scene's asset, and an item that never existed at all — claims of
    // possession, never of entitlement.
    let never_existed = Uuid::now_v7();
    let held = vec![
        GraphQLHeldItemInput {
            id: ItemId::SceneState(hidden_scene).to_wire(),
            fingerprint: hex(9),
        },
        GraphQLHeldItemInput {
            id: ItemId::CanvasAsset(hidden_asset).to_wire(),
            fingerprint: hex(1),
        },
        GraphQLHeldItemInput {
            id: ItemId::CanvasAsset(never_existed).to_wire(),
            fingerprint: hex(8),
        },
    ];

    let plan = world_sync_plan_impl(&state, player_id, false, world_id, held)
        .await
        .expect("a member must receive a plan");

    assert!(
        !plan
            .fetch
            .iter()
            .any(|i| i.id == ItemId::SceneState(hidden_scene)
                || i.id == ItemId::CanvasAsset(hidden_asset)),
        "unauthorized items must never be offered for fetch"
    );

    // Forbidden and nonexistent are the same answer, which is what makes
    // the answer useless as an oracle.
    assert!(plan.evict.contains(&ItemId::CanvasAsset(hidden_asset)));
    assert!(plan.evict.contains(&ItemId::SceneState(hidden_scene)));
    assert!(plan.evict.contains(&ItemId::CanvasAsset(never_existed)));

    // ...while the scene the player *may* see is still planned for,
    // proving the omissions above are targeted rather than a blanket
    // empty plan.
    assert!(
        plan.fetch
            .iter()
            .any(|i| i.id == ItemId::SceneState(visible_scene)),
        "the visible scene must still appear in the plan"
    );

    // The same call as the DM: the item is real, and the DM is told so.
    // Without this the test would also pass against a server that had
    // simply lost the asset.
    let dm_plan = world_sync_plan_impl(&state, owner_id, false, world_id, vec![])
        .await
        .expect("the owner must receive a plan");
    assert!(
        dm_plan
            .fetch
            .iter()
            .any(|i| i.id == ItemId::CanvasAsset(hidden_asset)),
        "the hidden asset must be visible to the world's DM"
    );
}

/// T034: losing access and being deleted must be indistinguishable. An
/// asset the caller may no longer see and an asset that never existed
/// must produce identical `evict` entries and no `fetch` entry at all —
/// the client cannot tell them apart, and must not try.
#[tokio::test]
async fn revoked_and_deleted_items_are_both_plain_evictions() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let hidden_scene = insert_scene(&mut conn, world_id, owner_id, "Hidden Scene", true);
    let revoked_asset = insert_asset(
        &mut conn,
        world_id,
        Some(hidden_scene),
        owner_id,
        Some(&hex(2)),
    );
    let deleted_asset = Uuid::now_v7(); // never inserted: "gone"
    let player_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    let plan = world_sync_plan_impl(
        &state,
        player_id,
        false,
        world_id,
        vec![
            GraphQLHeldItemInput {
                id: ItemId::CanvasAsset(revoked_asset).to_wire(),
                fingerprint: hex(2),
            },
            GraphQLHeldItemInput {
                id: ItemId::CanvasAsset(deleted_asset).to_wire(),
                fingerprint: hex(3),
            },
        ],
    )
    .await
    .expect("a member must receive a plan");

    assert!(plan.evict.contains(&ItemId::CanvasAsset(revoked_asset)));
    assert!(plan.evict.contains(&ItemId::CanvasAsset(deleted_asset)));
    assert!(
        plan.fetch.is_empty(),
        "neither a revoked nor a deleted item may be offered for fetch"
    );
}

/// T033: authorization is redone per call. The same manifest, from the
/// same user, must stop yielding content the moment membership ends —
/// there is nothing cached from the earlier successful call.
#[tokio::test]
async fn authorization_is_recomputed_on_every_call() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_test_scene(&mut conn, world_id, owner_id);
    let player_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    world_sync_plan_impl(&state, player_id, false, world_id, vec![])
        .await
        .expect("a member must receive a plan");

    sqlx::query!(
        "DELETE FROM world_members WHERE world_id = $1 AND user_id = $2",
        world_id,
        player_id,
    )
    .execute(&state.pg)
    .await
    .expect("failed to revoke membership");

    let err = world_sync_plan_impl(&state, player_id, false, world_id, vec![])
        .await
        .expect_err("a removed member must be refused on the very next call");
    assert!(matches!(err, WorldSyncPlanError::Forbidden));
}

/// The contract's core win: an item whose held fingerprint matches the
/// server's is omitted from both lists, while a NULL server hash is
/// always fetched rather than assumed unchanged (R3).
#[tokio::test]
async fn matched_items_are_silent_and_null_hashes_are_always_fetched() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
    let matched = insert_asset(&mut conn, world_id, Some(scene_id), owner_id, Some(&hex(4)));
    let unhashed = insert_asset(&mut conn, world_id, Some(scene_id), owner_id, None);

    let plan = world_sync_plan_impl(
        &state,
        owner_id,
        false,
        world_id,
        vec![
            GraphQLHeldItemInput {
                id: ItemId::CanvasAsset(matched).to_wire(),
                fingerprint: hex(4),
            },
            GraphQLHeldItemInput {
                id: ItemId::CanvasAsset(unhashed).to_wire(),
                fingerprint: hex(5),
            },
        ],
    )
    .await
    .expect("the owner must receive a plan");

    assert!(
        !plan
            .fetch
            .iter()
            .any(|i| i.id == ItemId::CanvasAsset(matched))
            && !plan.evict.contains(&ItemId::CanvasAsset(matched)),
        "a matching fingerprint must produce silence"
    );
    assert!(
        plan.fetch
            .iter()
            .any(|i| i.id == ItemId::CanvasAsset(unhashed)),
        "a NULL server hash must always be fetched, never assumed unchanged"
    );
}

/// The contract rejects malformed input rather than coercing it: a bad
/// fingerprint is a bug worth surfacing, and silently treating it as a
/// miss would re-fetch forever while looking healthy.
#[tokio::test]
async fn malformed_manifest_entries_are_rejected_not_coerced() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let bad_fp = world_sync_plan_impl(
        &state,
        owner_id,
        false,
        world_id,
        vec![GraphQLHeldItemInput {
            id: ItemId::CanvasAsset(Uuid::now_v7()).to_wire(),
            fingerprint: "NOTHEX".to_string(),
        }],
    )
    .await
    .expect_err("a malformed fingerprint must be rejected");
    assert!(matches!(
        bad_fp,
        WorldSyncPlanError::MalformedFingerprint { .. }
    ));

    let bad_id = world_sync_plan_impl(
        &state,
        owner_id,
        false,
        world_id,
        vec![GraphQLHeldItemInput {
            id: "compendium:not-a-thing".to_string(),
            fingerprint: hex(6),
        }],
    )
    .await
    .expect_err("an unknown item-id prefix must be rejected");
    assert!(matches!(bad_id, WorldSyncPlanError::MalformedItemId(_)));

    let too_many = world_sync_plan_impl(
        &state,
        owner_id,
        false,
        world_id,
        (0..MAX_HELD_ITEMS + 1)
            .map(|_| GraphQLHeldItemInput {
                id: ItemId::CanvasAsset(Uuid::now_v7()).to_wire(),
                fingerprint: hex(7),
            })
            .collect(),
    )
    .await
    .expect_err("an oversized manifest must be rejected");
    assert!(matches!(
        too_many,
        WorldSyncPlanError::TooManyHeldItems { .. }
    ));
}

/// T087: the hint answers "is anyone else at this table", and it answers
/// it for the whole plan at once — because the server does not know, and
/// deliberately never learns, which bytes any client actually holds.
///
/// Exercised through the process registry the resolver reads, rather than
/// by passing a literal, so a change that stops the resolver's question
/// ("is a peer reachable") from matching the registry's answer shows up
/// here.
#[tokio::test]
async fn peer_available_is_false_alone_and_true_once_another_session_is_live() {
    use crate::peer_signaling::registry;

    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let other_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, other_id, "Player");
    let asset_id = insert_asset(&mut conn, world_id, None, owner_id, Some(&hex(1)));

    async fn plan_now(
        state: &AppState,
        owner_id: Uuid,
        world_id: Uuid,
        peers: bool,
    ) -> GraphQLSyncPlan {
        let p = world_sync_plan_impl(state, owner_id, false, world_id, vec![])
            .await
            .expect("the owner must receive a plan");
        to_graphql_plan(p, peers)
    }

    // Alone. The owner's own session does not count as a peer to itself —
    // a second tab shares the browser origin, and therefore shares the
    // very cache a transfer would be filling.
    let (_own, _own_rx) = registry().register(world_id, format!("own-{world_id}"), owner_id);
    let alone = plan_now(
        &state,
        owner_id,
        world_id,
        registry().has_peer_for(world_id, owner_id),
    )
    .await;
    assert!(
        alone
            .fetch
            .iter()
            .any(|i| i.id == ItemId::CanvasAsset(asset_id).to_wire()),
        "the fixture asset must actually be in the plan, or this asserts nothing"
    );
    assert!(
        alone.fetch.iter().all(|i| !i.peer_available),
        "with nobody else connected a client must be told not to bother trying peers"
    );

    // Somebody else joins.
    let (theirs, _their_rx) = registry().register(world_id, format!("theirs-{world_id}"), other_id);
    let together = plan_now(
        &state,
        owner_id,
        world_id,
        registry().has_peer_for(world_id, owner_id),
    )
    .await;
    assert!(
        together.fetch.iter().all(|i| i.peer_available),
        "another live session in the same world makes peers worth attempting"
    );

    // And it is reachability, not history: when they go, it goes.
    drop(theirs);
    let after = plan_now(
        &state,
        owner_id,
        world_id,
        registry().has_peer_for(world_id, owner_id),
    )
    .await;
    assert!(after.fetch.iter().all(|i| !i.peer_available));
}
