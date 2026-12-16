//! A Player cannot administer the world they play in.
//!
//! # Why this exists
//!
//! A Game Master on vtt-dev reported that their Players could see the world's
//! settings, its delete button and its invite-link generator. The dashboard
//! drew those controls for every member. These tests hold the server's half
//! of the line: every world-administration operation, sent through the real
//! schema by a `Player` member (and by a signed-in stranger), is refused and
//! changes nothing, while the same document sent by the world's owner works.
//!
//! The documents are sent through the schema rather than to the `_impl`
//! functions so that a resolver that forgot to call its `_impl`'s gate, or a
//! new root field that skipped one, is caught here too.

use async_graphql::Request;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

fn schema(state: AppState) -> crate::graphql::AppSchema {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state)
    .finish()
}

fn signed_in(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "User".to_string(),
        disabled: false,
    }
}

/// Everything about the world that an administration operation could change,
/// read straight from the tables rather than through a resolver.
async fn fingerprint(conn: &mut PgConnection, world: Uuid) -> String {
    let row = sqlx::query!(
        "SELECT name, game_system_id, interface_pack_id, session_notes,
                allow_player_created_actors, allow_player_actor_art,
                genie_resource_carryover_enabled, default_scene_grid_type,
                auto_apply_npc_damage, updated_at
         FROM worlds WHERE id = $1 LIMIT 1",
        world,
    )
    .fetch_optional(&mut *conn)
    .await
    .unwrap()
    .map(|r| {
        (
            r.name,
            r.game_system_id,
            r.interface_pack_id,
            r.session_notes,
            r.allow_player_created_actors,
            r.allow_player_actor_art,
            r.genie_resource_carryover_enabled,
            r.default_scene_grid_type,
            r.auto_apply_npc_damage,
            r.updated_at,
        )
    });
    let members: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT user_id, role FROM world_members WHERE world_id = $1 ORDER BY user_id",
        world,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.user_id, r.role))
    .collect();
    let invites: Vec<(Uuid, bool)> = sqlx::query!(
        "SELECT id, revoked FROM world_invites WHERE world_id = $1 ORDER BY id",
        world,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.id, r.revoked))
    .collect();
    let grants = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "n!" FROM world_authoring_tool_grants"#)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    format!("{row:?} {members:?} {invites:?} grants={grants}")
}

async fn member_row_id(conn: &mut PgConnection, world: Uuid, user: Uuid) -> Uuid {
    sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        world,
        user,
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

/// Every world-administration root field, with `{world}`, `{invite}`, `{gm}`,
/// `{player}` and `{player_member}` filled in per test.
const ADMINISTRATION: &[(&str, &str)] = &[
    (
        "deleteWorld",
        r#"mutation { deleteWorld(id: "{world}") { id } }"#,
    ),
    (
        "renameWorld",
        r#"mutation { renameWorld(worldId: "{world}", worldName: "Taken over") { id } }"#,
    ),
    (
        "updateWorldGameSystem",
        r#"mutation { updateWorldGameSystem(input: { worldId: "{world}", gameSystemId: "dnd5e" }) { id } }"#,
    ),
    (
        "updateWorldSessionNotes",
        r#"mutation { updateWorldSessionNotes(input: { worldId: "{world}", notes: "rewritten" }) { id } }"#,
    ),
    (
        "updateWorldInterfacePack",
        r#"mutation { updateWorldInterfacePack(input: { worldId: "{world}", interfacePackId: null }) { id } }"#,
    ),
    (
        "updateWorldAllowPlayerCreatedActors",
        r#"mutation { updateWorldAllowPlayerCreatedActors(input: { worldId: "{world}", allow: true }) { id } }"#,
    ),
    (
        "updateWorldAllowPlayerActorArt",
        r#"mutation { updateWorldAllowPlayerActorArt(input: { worldId: "{world}", allow: false }) { id } }"#,
    ),
    (
        "updateWorldGenieResourceCarryover",
        r#"mutation { updateWorldGenieResourceCarryover(input: { worldId: "{world}", enabled: true }) { id } }"#,
    ),
    (
        "updateWorldDefaultSceneGridType",
        r#"mutation { updateWorldDefaultSceneGridType(input: { worldId: "{world}", gridType: "hex" }) { id } }"#,
    ),
    (
        "updateWorldAutoApplyNpcDamage",
        r#"mutation { updateWorldAutoApplyNpcDamage(input: { worldId: "{world}", enabled: true }) { id } }"#,
    ),
    (
        "setWorldSystemSetting",
        r#"mutation { setWorldSystemSetting(worldId: "{world}", key: "anything", value: true) { key } }"#,
    ),
    (
        "generateInviteCode",
        r#"mutation { generateInviteCode(input: { worldId: "{world}", maxUses: 5 }) { inviteCode } }"#,
    ),
    (
        "revokeInviteCode",
        r#"mutation { revokeInviteCode(inviteId: "{invite}") { id } }"#,
    ),
    (
        "rotateInviteCode",
        r#"mutation { rotateInviteCode(inviteId: "{invite}") { id } }"#,
    ),
    (
        "updateMemberRole (promote self)",
        r#"mutation { updateMemberRole(input: { worldId: "{world}", userId: "{player}", role: "Owner" }) { role } }"#,
    ),
    (
        "updateMemberRole (demote the GM)",
        r#"mutation { updateMemberRole(input: { worldId: "{world}", userId: "{gm}", role: "Player" }) { role } }"#,
    ),
    (
        "removeMember",
        r#"mutation { removeMember(worldId: "{world}", userId: "{gm}") }"#,
    ),
    (
        "setAuthoringToolGrant",
        r#"mutation { setAuthoringToolGrant(worldId: "{world}", worldMemberId: "{player_member}", tool: "walls", granted: true) }"#,
    ),
    (
        "beginLoreRepositoryConnection",
        r#"mutation { beginLoreRepositoryConnection(worldId: "{world}") { __typename } }"#,
    ),
    (
        "removeLoreRepositoryConnection",
        r#"mutation { removeLoreRepositoryConnection(worldId: "{world}") }"#,
    ),
    (
        "worldInvites",
        r#"query { worldInvites(worldId: "{world}") { inviteCode } }"#,
    ),
];

struct Table {
    state: AppState,
    world: Uuid,
    owner: Uuid,
    gm: Uuid,
    player: Uuid,
    outsider: Uuid,
    invite: Uuid,
    player_member: Uuid,
}

async fn table() -> Table {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let gm = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, gm, "GM");
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");
    let outsider = insert_test_user(&mut db);
    let player_member = member_row_id(&mut *state.pg.acquire().await.unwrap(), world, player).await;

    // The owner mints the link the revoke and rotate attempts aim at, through
    // the same schema — so the link is a real one.
    let response = schema(state.clone())
        .execute(
            Request::new(format!(
                r#"mutation {{ generateInviteCode(input: {{ worldId: "{world}", maxUses: 5 }}) {{ id }} }}"#
            ))
            .data(signed_in(owner)),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let json = serde_json::to_value(&response.data).unwrap();
    let invite = json["generateInviteCode"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    Table {
        state,
        world,
        owner,
        gm,
        player,
        outsider,
        invite,
        player_member,
    }
}

fn fill(template: &str, t: &Table) -> String {
    template
        .replace("{world}", &t.world.to_string())
        .replace("{invite}", &t.invite.to_string())
        .replace("{gm}", &t.gm.to_string())
        .replace("{player_member}", &t.player_member.to_string())
        .replace("{player}", &t.player.to_string())
}

async fn assert_every_operation_refused(t: &Table, caller: Uuid, who: &str) {
    let schema = schema(t.state.clone());
    let before = fingerprint(&mut *t.state.pg.acquire().await.unwrap(), t.world).await;

    for (operation, template) in ADMINISTRATION {
        let response = schema
            .execute(Request::new(fill(template, t)).data(signed_in(caller)))
            .await;
        let json = serde_json::to_value(&response).unwrap();
        assert!(
            !response.errors.is_empty(),
            "a {who} was allowed `{operation}`: {json}"
        );
        assert!(
            json["data"].is_null(),
            "`{operation}` answered a {who} with data: {json}"
        );
        // The refusal must be the permission gate, not an input the test got
        // wrong: an invalid input would refuse the owner too, and hide a hole.
        let message = response.errors[0].message.to_lowercase();
        assert!(
            [
                "forbidden",
                "only",
                "permission",
                "not a member",
                "not authorized",
                "not allowed",
                "owner",
            ]
            .iter()
            .any(|word| message.contains(word)),
            "`{operation}` refused a {who}, but not for lack of authority: {message}"
        );
        assert_eq!(
            fingerprint(&mut *t.state.pg.acquire().await.unwrap(), t.world).await,
            before,
            "`{operation}` by a {who} changed the world"
        );
    }
}

#[tokio::test]
async fn a_player_cannot_administer_the_world() {
    let t = table().await;
    assert_every_operation_refused(&t, t.player, "Player").await;
}

#[tokio::test]
async fn a_stranger_cannot_administer_the_world() {
    let t = table().await;
    assert_every_operation_refused(&t, t.outsider, "non-member").await;
}

/// Deleting ends the world for everyone, so it stays with the Owner: a Game
/// Master, who runs the table, is refused too.
#[tokio::test]
async fn only_the_owner_deletes_the_world() {
    let t = table().await;
    let schema = schema(t.state.clone());
    let document = format!(r#"mutation {{ deleteWorld(id: "{}") {{ id }} }}"#, t.world);

    let by_gm = schema
        .execute(Request::new(document.clone()).data(signed_in(t.gm)))
        .await;
    assert!(!by_gm.errors.is_empty(), "a GM deleted the world");

    let by_owner = schema
        .execute(Request::new(document).data(signed_in(t.owner)))
        .await;
    assert!(by_owner.errors.is_empty(), "{:?}", by_owner.errors);
    assert_eq!(
        fingerprint(&mut *t.state.pg.acquire().await.unwrap(), t.world)
            .await
            .split(' ')
            .next(),
        Some("None"),
        "the owner's delete left the world in place"
    );
}

/// The positive control for the invite operations: a Game Master may manage
/// links, so a refusal above is about the Player, not about the document.
#[tokio::test]
async fn a_game_master_manages_invite_links() {
    let t = table().await;
    let schema = schema(t.state.clone());
    for template in [
        r#"query { worldInvites(worldId: "{world}") { inviteCode } }"#,
        r#"mutation { generateInviteCode(input: { worldId: "{world}", maxUses: 5 }) { inviteCode } }"#,
        r#"mutation { revokeInviteCode(inviteId: "{invite}") { id } }"#,
    ] {
        let response = schema
            .execute(Request::new(fill(template, &t)).data(signed_in(t.gm)))
            .await;
        assert!(
            response.errors.is_empty(),
            "{template}: {:?}",
            response.errors
        );
    }
}
