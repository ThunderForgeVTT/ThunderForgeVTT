//! Spec 031 (T032b, FR-046): a Game Master handing one player one tool.
//!
//! # Why a row per tool rather than a list on the member
//!
//! The alternative was a `authoring_tools TEXT[]` column on `world_members`,
//! written whole. It loses the two things this shape gives for nothing: a
//! grant carries its own provenance (which Game Master handed it out, and
//! when), and two Game Masters toggling different tools in the same minute
//! cannot overwrite each other, because they are writing different rows.
//! Whole-list writes would make the second one silently undo the first.
//!
//! # Why granting is an upsert and revoking is a delete
//!
//! A grant is held or it is not. A `granted BOOLEAN` column would spell "not
//! held" two ways — a false row and no row — and only one of those survives
//! the `ON DELETE CASCADE` that removes a departed member's grants, so the
//! two spellings would drift the moment somebody left and rejoined.
//!
//! # Who may write
//!
//! Only a DM of the world, checked here with the same `is_dm_of_world` every
//! other GM-only world mutation uses (Constitution Principle III: the refusal
//! lives at the data boundary, not in the settings page that renders the
//! toggles). A player calling this directly is not a DM of their own world
//! and is refused — which is the whole point, since the one thing a
//! permission like this must never allow is its subject widening it.

use async_graphql::{Context, Error, ErrorExtensions, Result as GraphQLResult};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::auth::authoring_tools::{AUTHORING_TOOLS, PLAYER_DEFAULT_TOOLS, resolve_member_tools};
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;
use crate::world_events::{EVENT_CODE_AUTHORING_TOOLS_CHANGED, record_world_event_pg};

/// What this membership may use, in declaration order: spec 082's defaults
/// less what was revoked, plus what was granted.
///
/// For a player's membership, which is the only kind the settings page
/// configures. A DM holds every tool whatever these rows say, and
/// `auth::authoring_tools::effective_authoring_tools` answers that.
pub async fn member_tools(
    conn: &mut PgConnection,
    world_member_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let granted = sqlx::query_scalar!(
        "SELECT tool FROM world_authoring_tool_grants WHERE world_member_id = $1",
        world_member_id
    )
    .fetch_all(&mut *conn)
    .await?;
    let revoked = sqlx::query_scalar!(
        "SELECT tool FROM world_authoring_tool_revocations WHERE world_member_id = $1",
        world_member_id
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(resolve_member_tools(&granted, &revoked))
}

/// The grant write itself, in one transaction (see the impl below).
async fn write_grant(
    conn: &mut PgConnection,
    caller_id: Uuid,
    world_id: Uuid,
    world_member_id: Uuid,
    tool: &str,
    granted: bool,
) -> Result<Vec<String>, sqlx::Error> {
    let mut tx = conn.begin().await?;

    // Both the id *and* the world. `world_member_id` alone would let a
    // Game Master of one world edit a membership of another simply by
    // naming it, since the DM check above is about `world_id` and this
    // row is the only thing that ties the two together.
    let member = sqlx::query!(
        "SELECT id, user_id FROM world_members WHERE id = $1 AND world_id = $2 LIMIT 1",
        world_member_id,
        world_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    let (member_id, member_user_id) = (member.id, member.user_id);

    // Spec 082: a default tool is held until revoked, so taking it
    // away writes a revocation and handing it back deletes one. The
    // other tools are granted as before.
    let is_default = PLAYER_DEFAULT_TOOLS.contains(&tool);
    match (is_default, granted) {
        (true, false) => {
            sqlx::query!(
                "INSERT INTO world_authoring_tool_revocations (world_member_id, tool, revoked_by)
                 VALUES ($1, $2, $3)
                 ON CONFLICT (world_member_id, tool) DO NOTHING",
                member_id,
                tool,
                caller_id,
            )
            .execute(&mut *tx)
            .await?;
        }
        (true, true) => {
            sqlx::query!(
                "DELETE FROM world_authoring_tool_revocations
                 WHERE world_member_id = $1 AND tool = $2",
                member_id,
                tool,
            )
            .execute(&mut *tx)
            .await?;
        }
        (false, true) => {
            // `created_by` is deliberately not touched on conflict: it records
            // who first handed this tool out, and a second Game Master
            // clicking an already-lit toggle has not granted anything.
            sqlx::query!(
                "INSERT INTO world_authoring_tool_grants
                     (world_member_id, tool, created_by, updated_by)
                 VALUES ($1, $2, $3, $3)
                 ON CONFLICT (world_member_id, tool)
                 DO UPDATE SET updated_by = EXCLUDED.updated_by, updated_at = now()",
                member_id,
                tool,
                caller_id,
            )
            .execute(&mut *tx)
            .await?;
        }
        (false, false) => {
            sqlx::query!(
                "DELETE FROM world_authoring_tool_grants WHERE world_member_id = $1 AND tool = $2",
                member_id,
                tool,
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    // Spec 082 SC-005: the player's rail re-asks on this, so a tool
    // taken away goes without a reload. A failed event rolls the write back.
    record_world_event_pg(
        &mut tx,
        world_id,
        EVENT_CODE_AUTHORING_TOOLS_CHANGED,
        Some(serde_json::json!({ "userId": member_user_id })),
        caller_id,
    )
    .await
    .map_err(|e| sqlx::Error::Protocol(e.message))?;

    let tools = member_tools(&mut tx, member_id).await?;
    tx.commit().await?;
    Ok(tools)
}

/// Testable core of `AuthoringToolMutation::set_authoring_tool_grant`.
///
/// Returns the member's effective tools after the write, so the settings page renders
/// what the table says rather than what it hoped the click did. Idempotent in
/// both directions: granting what is already granted refreshes `updated_by`,
/// revoking what is not granted removes nothing and is not an error.
pub async fn set_authoring_tool_grant_impl(
    state: &AppState,
    caller_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    world_member_id: Uuid,
    tool: String,
    granted: bool,
) -> GraphQLResult<Vec<String>> {
    if !is_dm_of_world(state, caller_id, is_admin, world_id).await? {
        return Err(
            Error::new("Only Owners and GMs can change a player's authoring tools")
                .extend_with(|_, ext| ext.set("code", "FORBIDDEN")),
        );
    }

    // Checked against the declaration before anything is written. The column
    // is open text on purpose (renaming a tool must not be a migration), so
    // this is the door that keeps a typo out of it — and a row naming a tool
    // no build has would be a permission nobody could ever see or revoke.
    if !AUTHORING_TOOLS.contains(&tool.as_str()) {
        return Err(Error::new(format!("Unknown authoring tool '{tool}'")));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let tools = write_grant(
        &mut conn,
        caller_id,
        world_id,
        world_member_id,
        &tool,
        granted,
    )
    .await
    .map_err(|e| match crate::db::Failure::of(&e) {
        crate::db::Failure::NotFound => Error::new("That player is not a member of this world"),
        _ => Error::new(format!("Failed to update authoring tools: {e}")),
    })?;

    Ok(tools)
}

#[derive(Default)]
pub struct AuthoringToolMutation;

#[async_graphql::Object]
impl AuthoringToolMutation {
    /// Grant (`granted: true`) or revoke a single authoring tool for a single
    /// member of a world. Owner/GM only. For `select` and `shapes`, which a
    /// player holds by default, `granted: false` takes the tool away and
    /// `true` hands it back. Returns that member's effective tools after the
    /// write.
    async fn set_authoring_tool_grant(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        world_member_id: Uuid,
        tool: String,
        granted: bool,
    ) -> GraphQLResult<Vec<String>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        set_authoring_tool_grant_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            world_member_id,
            tool,
            granted,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::authoring_tools::effective_authoring_tools;
    use crate::graphql::mutations_invites::remove_member_impl;
    use crate::test_support::pg::{
        TestDb, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    /// The rows a member holds, read straight from the table.
    ///
    /// Every assertion below goes through this rather than through a
    /// mutation's return value: a mutation that returned the right list while
    /// writing the wrong rows would pass a test written the other way, and the
    /// rows are what the resolver and the cascade both see.
    fn rows_for(db: &mut TestDb, world_member_id: Uuid) -> Vec<String> {
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT tool FROM world_authoring_tool_grants
                     WHERE world_member_id = $1 ORDER BY tool ASC",
                    world_member_id
                )
                .fetch_all(c)
                .await
                .expect("grant rows")
            })
        })
    }

    /// `(created_by, updated_by)` of a member's one grant row.
    fn provenance(db: &mut TestDb, world_member_id: Uuid) -> (Uuid, Uuid) {
        db.run(move |c| {
            Box::pin(async move {
                let row = sqlx::query!(
                    "SELECT created_by, updated_by FROM world_authoring_tool_grants
                     WHERE world_member_id = $1 LIMIT 1",
                    world_member_id
                )
                .fetch_one(c)
                .await
                .expect("provenance");
                (row.created_by, row.updated_by)
            })
        })
    }

    /// The member row id for a user in a world — what the mutation names.
    fn member_id_of(db: &mut TestDb, world_id: Uuid, user_id: Uuid) -> Uuid {
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
                    world_id,
                    user_id,
                )
                .fetch_one(c)
                .await
                .expect("membership")
            })
        })
    }

    /// FR-046: a Game Master grants one tool, and a row appears naming it.
    #[tokio::test]
    async fn a_grant_writes_one_row_and_the_player_resolves_to_it() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        set_authoring_tool_grant_impl(
            &state,
            owner_id,
            false,
            world_id,
            member_id,
            "walls".to_string(),
            true,
        )
        .await
        .expect("grant");

        let mut conn = test_db();
        assert_eq!(rows_for(&mut conn, member_id), vec!["walls".to_string()]);

        // Provenance, per Constitution Principle III: the Game Master who
        // handed it out is on the row, not the player it was handed to.
        let (created_by, updated_by) = provenance(&mut conn, member_id);
        assert_eq!((created_by, updated_by), (owner_id, owner_id));
        drop(conn);

        let tools = effective_authoring_tools(&state, player_id, false, world_id)
            .await
            .expect("resolution");
        // Spec 082: on top of the Select and Shapes every player holds.
        assert_eq!(tools, vec!["select", "walls", "shapes"]);
    }

    /// FR-046's other half: a revoke removes the row, and the tool goes with
    /// it. Asserted on the table because "the toggle is off" is a picture.
    #[tokio::test]
    async fn a_revoke_removes_the_row() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        for tool in ["walls", "lights"] {
            set_authoring_tool_grant_impl(
                &state,
                owner_id,
                false,
                world_id,
                member_id,
                tool.to_string(),
                true,
            )
            .await
            .expect("grant");
        }

        set_authoring_tool_grant_impl(
            &state,
            owner_id,
            false,
            world_id,
            member_id,
            "walls".to_string(),
            false,
        )
        .await
        .expect("revoke");

        let mut conn = test_db();
        assert_eq!(
            rows_for(&mut conn, member_id),
            vec!["lights".to_string()],
            "revoking one tool must leave the others alone"
        );
        drop(conn);

        let tools = effective_authoring_tools(&state, player_id, false, world_id)
            .await
            .expect("resolution");
        assert_eq!(tools, vec!["select", "lights", "shapes"]);
    }

    /// The refusal that matters: a player cannot grant themselves anything.
    ///
    /// Asserted on the table rather than on the error, because an error
    /// returned after a successful write would be the same bug wearing a
    /// message.
    #[tokio::test]
    async fn a_player_cannot_grant_themselves_a_tool() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        let refused = set_authoring_tool_grant_impl(
            &state,
            player_id,
            false,
            world_id,
            member_id,
            "walls".to_string(),
            true,
        )
        .await;
        assert!(
            refused.is_err(),
            "a player must not grant themselves a tool"
        );

        // And not for another player either — a player with a friend is still
        // not a Game Master.
        let mut conn = test_db();
        let other_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, other_id, "Player");
        let other_member_id = member_id_of(&mut conn, world_id, other_id);
        drop(conn);

        assert!(
            set_authoring_tool_grant_impl(
                &state,
                player_id,
                false,
                world_id,
                other_member_id,
                "walls".to_string(),
                true,
            )
            .await
            .is_err()
        );

        let mut conn = test_db();
        assert!(rows_for(&mut conn, member_id).is_empty());
        assert!(rows_for(&mut conn, other_member_id).is_empty());
    }

    /// A tool name the declaration does not carry is refused, so nothing can
    /// write a permission that no surface could ever show or take back.
    #[tokio::test]
    async fn an_undeclared_tool_is_refused() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        assert!(
            set_authoring_tool_grant_impl(
                &state,
                owner_id,
                false,
                world_id,
                member_id,
                "wombat".to_string(),
                true,
            )
            .await
            .is_err()
        );

        let mut conn = test_db();
        assert!(rows_for(&mut conn, member_id).is_empty());
    }

    /// Removing a member leaves no grants behind — the leak ADR-050 was
    /// written about, where a removed member's rows survived and were restored
    /// on readmission.
    ///
    /// Nothing in `remove_member_impl` mentions this table: the rows hang off
    /// `world_members(id)` and go with it by `ON DELETE CASCADE`. This test
    /// exists to prove that, and it is the reason the table is not keyed on
    /// `(world_id, user_id)`, which could not cascade and would have needed a
    /// sixth hand-written cleanup block.
    #[tokio::test]
    async fn removing_a_member_takes_their_grants_with_them() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        for tool in ["walls", "lights"] {
            set_authoring_tool_grant_impl(
                &state,
                owner_id,
                false,
                world_id,
                member_id,
                tool.to_string(),
                true,
            )
            .await
            .expect("grant");
        }

        remove_member_impl(&state, owner_id, world_id, player_id)
            .await
            .expect("removal");

        let mut conn = test_db();
        assert!(
            rows_for(&mut conn, member_id).is_empty(),
            "a removed member must leave no grant rows"
        );

        // Readmitted, they are a new membership with nothing on it.
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let new_member_id = member_id_of(&mut conn, world_id, player_id);
        assert!(rows_for(&mut conn, new_member_id).is_empty());
        drop(conn);

        let tools = effective_authoring_tools(&state, player_id, false, world_id)
            .await
            .expect("resolution");
        assert_eq!(
            tools,
            vec!["select", "shapes"],
            "readmission must not restore what was granted before"
        );
    }

    /// A grant belongs to one world. Naming a membership of another world,
    /// while holding a Game Master's chair in this one, must write nothing.
    #[tokio::test]
    async fn a_membership_of_another_world_cannot_be_granted() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let other_owner_id = insert_test_user(&mut conn);
        let other_world_id = insert_test_world(&mut conn, other_owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, other_world_id, player_id, "Player");
        let foreign_member_id = member_id_of(&mut conn, other_world_id, player_id);
        drop(conn);

        assert!(
            set_authoring_tool_grant_impl(
                &state,
                owner_id,
                false,
                world_id,
                foreign_member_id,
                "walls".to_string(),
                true,
            )
            .await
            .is_err()
        );

        let mut conn = test_db();
        assert!(rows_for(&mut conn, foreign_member_id).is_empty());
    }

    /// Spec 082: Select and Shapes are held by default, so turning one off
    /// writes a revocation, and turning it back on deletes it. No grant row
    /// ever names a default tool.
    #[tokio::test]
    async fn turning_a_default_tool_off_writes_a_revocation() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        let after_off = set_authoring_tool_grant_impl(
            &state,
            owner_id,
            false,
            world_id,
            member_id,
            "shapes".to_string(),
            false,
        )
        .await
        .expect("revoke");
        assert_eq!(after_off, vec!["select"]);

        let mut conn = test_db();
        let revoked: Vec<(String, Option<Uuid>)> = sqlx::query!(
            "SELECT tool, revoked_by FROM world_authoring_tool_revocations
             WHERE world_member_id = $1",
            member_id
        )
        .fetch_all(&state.pg)
        .await
        .expect("revocations")
        .into_iter()
        .map(|row| (row.tool, row.revoked_by))
        .collect();
        assert_eq!(revoked, vec![("shapes".to_string(), Some(owner_id))]);
        assert!(rows_for(&mut conn, member_id).is_empty());
        drop(conn);

        let tools = effective_authoring_tools(&state, player_id, false, world_id)
            .await
            .expect("resolution");
        assert_eq!(tools, vec!["select"]);

        let after_on = set_authoring_tool_grant_impl(
            &state,
            owner_id,
            false,
            world_id,
            member_id,
            "shapes".to_string(),
            true,
        )
        .await
        .expect("hand back");
        assert_eq!(after_on, vec!["select", "shapes"]);

        let mut conn = test_db();
        let left = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM world_authoring_tool_revocations
               WHERE world_member_id = $1"#,
            member_id
        )
        .fetch_one(&state.pg)
        .await
        .expect("count");
        assert_eq!(left, 0, "handing a default back deletes its revocation");
        assert!(rows_for(&mut conn, member_id).is_empty());
    }

    /// Spec 082 SC-005: every change is told to the world, naming whose tools
    /// changed, so that player's rail re-asks without a reload.
    #[tokio::test]
    async fn a_change_tells_the_world_whose_tools_changed() {
        use crate::world_events::EVENT_CODE_AUTHORING_TOOLS_CHANGED;

        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        for granted in [false, true] {
            set_authoring_tool_grant_impl(
                &state,
                owner_id,
                false,
                world_id,
                member_id,
                "shapes".to_string(),
                granted,
            )
            .await
            .expect("write");
        }

        let told = sqlx::query_scalar!(
            "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2",
            world_id,
            EVENT_CODE_AUTHORING_TOOLS_CHANGED,
        )
        .fetch_all(&state.pg)
        .await
        .expect("events");
        let who = serde_json::json!({ "userId": player_id });
        assert_eq!(told, vec![Some(who.clone()), Some(who)]);
    }

    /// Granting twice is one row, not two — the settings page's toggle is a
    /// state, and a double click is still that state.
    #[tokio::test]
    async fn granting_the_same_tool_twice_keeps_one_row() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let gm_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, gm_id, "GM");
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let member_id = member_id_of(&mut conn, world_id, player_id);
        drop(conn);

        for caller in [owner_id, gm_id] {
            set_authoring_tool_grant_impl(
                &state,
                caller,
                false,
                world_id,
                member_id,
                "tokens".to_string(),
                true,
            )
            .await
            .expect("grant");
        }

        let mut conn = test_db();
        assert_eq!(rows_for(&mut conn, member_id), vec!["tokens".to_string()]);

        // The second Game Master touched it last, and the first still holds
        // authorship — which is what an argument about a player's tools asks.
        let (created_by, updated_by) = provenance(&mut conn, member_id);
        assert_eq!((created_by, updated_by), (owner_id, gm_id));
    }
}
