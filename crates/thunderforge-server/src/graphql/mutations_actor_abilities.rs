//! Spec 025: an actor's known abilities — "this NPC knows Fireball"
//! (`actorAbilities`, `attachAbilityToActor`, `detachAbilityFromActor`).
//! See contracts/graphql-actor-abilities.md.
//!
//! **The load-bearing rule: permission is checked against the ACTOR, never the
//! ability** (FR-022). A user with Editor on an actor may attach any ability
//! in that world to them, even one they only have Viewer access to; conversely
//! Owner on an ability grants no right to attach it to an actor they cannot
//! edit. This is spec 013's rule for inventory, and it is what makes "the GM
//! equips an NPC with a spell the players can't read yet" work.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::types::{ActorPermissionLevel, GraphQLActorAbilityEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::ActorAbilityEntry;
use crate::play_pause::gate::refuse_world_if_paused;
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct AttachAbilityToActorInput {
    pub actor_id: Uuid,
    pub ability_id: Uuid,
}

/// A joined row: the entry plus whatever survives of its ability.
type EntryRow = (ActorAbilityEntry, Option<String>, Option<bool>);

/// The name shown in place of a tombstoned ability for a non-DM caller.
pub const REDACTED_ABILITY_NAME: &str = "REDACTED";

fn to_graphql(row: EntryRow, caller_is_dm: bool) -> GraphQLActorAbilityEntry {
    let (entry, classification, gm_only) = row;
    let is_tombstone = entry.ability_id.is_none();
    GraphQLActorAbilityEntry {
        id: entry.id,
        actor_id: entry.actor_id,
        ability_id: entry.ability_id,
        // Fail closed: a tombstone carries no gm_only flag to check, so a
        // non-DM never sees the snapshotted name.
        ability_name: if is_tombstone && !caller_is_dm {
            REDACTED_ABILITY_NAME.to_string()
        } else {
            entry.ability_name_snapshot
        },
        // The identity as stored, or `None` for a tombstoned row. Never
        // coerced to another type: an ability whose type this world does not
        // recognise is still that type (FR-034).
        classification: classification
            .as_deref()
            .map(crate::graphql::types::normalise_classification),
        gm_only: gm_only.unwrap_or(false),
        attack_effects: crate::graphql::types::link_attack_effects(entry.attack.as_ref()),
        details: entry.details,
        choice: entry.choice,
    }
}

async fn actor_world_id(state: &AppState, actor_id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?
    .ok_or_else(|| Error::new("Actor not found"))
}

/// Testable core of `ActorAbilityQuery::actor_abilities` (FR-023).
///
/// Requires Viewer **on the actor**. GM-only abilities are filtered out for a
/// non-DM, silently — no placeholder, no count, no ordering gap, so a player
/// cannot infer that anything was withheld (FR-024b).
///
/// Tombstoned entries (ability deleted) keep their row so the actor's history
/// stays legible, but their **name is redacted for non-DMs**.
///
/// Once an ability row is gone there is no `gm_only` flag left to consult, so
/// there is no way to tell whether a tombstone used to be secret. Rather than
/// leak the name of a deleted GM-only ability, this fails closed: every
/// tombstone reads `REDACTED` to a non-DM. The cost is that a player also
/// stops seeing the name of an ordinary deleted ability — an acceptable trade,
/// since a deleted ability's name is of little use to a player and the
/// alternative leaks secrets.
pub async fn actor_abilities_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<Vec<GraphQLActorAbilityEntry>> {
    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Viewer,
    )
    .await?;
    crate::auth::npc_visibility::require_actor_visible(
        state,
        crate::auth::viewer::Viewer::caller(user_id, is_admin),
        actor_id,
    )
    .await?;

    let world_id = actor_world_id(state, actor_id).await?;
    let caller_is_dm = is_dm_of_world(state, user_id, is_admin, world_id).await?;

    // Spec 048 FR-037: a link to staged content is not delivered.
    let rows: Vec<EntryRow> = sqlx::query!(
        r#"SELECT aa.id, aa.actor_id, aa.ability_id, aa.ability_name_snapshot, aa.created_at,
                  aa.updated_at, aa.staged_id, aa.prepared, aa.granted_by, aa.uses_max,
                  aa.uses_used, aa.recharge, aa.choice, aa.details, aa.attack,
                  ab.classification AS "classification?", ab.gm_only AS "gm_only?"
           FROM world_actor_abilities aa
           LEFT JOIN world_abilities ab ON aa.ability_id = ab.id
           WHERE aa.actor_id = $1 AND aa.staged_id IS NULL
           ORDER BY aa.ability_name_snapshot ASC"#,
        actor_id
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor abilities"))?
    .into_iter()
    .map(|r| {
        (
            ActorAbilityEntry {
                id: r.id,
                actor_id: r.actor_id,
                ability_id: r.ability_id,
                ability_name_snapshot: r.ability_name_snapshot,
                created_at: r.created_at,
                updated_at: r.updated_at,
                staged_id: r.staged_id,
                prepared: r.prepared,
                granted_by: r.granted_by,
                uses_max: r.uses_max,
                uses_used: r.uses_used,
                recharge: r.recharge,
                choice: r.choice,
                details: r.details,
                attack: r.attack,
            },
            r.classification,
            r.gm_only,
        )
    })
    .collect();

    Ok(rows
        .into_iter()
        // FR-024b: a live GM-only ability is omitted for a non-DM. A
        // tombstoned row (gm_only = None) is kept — see the doc comment.
        .filter(|(_, _, gm_only)| caller_is_dm || !gm_only.unwrap_or(false))
        .map(|row| to_graphql(row, caller_is_dm))
        .collect())
}

/// Testable core of `attach_ability_to_actor` (FR-021, FR-022).
///
/// Re-attaching an already-known ability is a **no-op returning the existing
/// entry**, not an error and not a duplicate row.
pub async fn attach_ability_to_actor_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AttachAbilityToActorInput,
) -> GraphQLResult<GraphQLActorAbilityEntry> {
    // FR-022: the ACTOR's permission, deliberately not the ability's.
    require_actor_permission(
        state,
        user_id,
        is_admin,
        input.actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;

    let actor_world = actor_world_id(state, input.actor_id).await?;
    refuse_world_if_paused(state, actor_world).await?;

    let ability_id = input.ability_id;
    let actor_id = input.actor_id;

    let ability = sqlx::query!(
        "SELECT world_id, name, classification, gm_only FROM world_abilities
         WHERE id = $1 LIMIT 1",
        ability_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load ability"))?
    .ok_or_else(|| Error::new("Ability not found"))?;

    let (ability_world, ability_name, classification, gm_only) = (
        ability.world_id,
        ability.name,
        ability.classification,
        ability.gm_only,
    );

    // Neither the FKs nor the UNIQUE constraint prevent a cross-world
    // reference, so it needs an explicit guard.
    if ability_world != actor_world {
        return Err(Error::new(
            "That ability belongs to a different world than this actor",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // FR-021: re-attaching is a no-op. DO NOTHING returns no row, so fall
    // back to selecting the existing one.
    let attach = async {
        let inserted = sqlx::query_as!(
            ActorAbilityEntry,
            "INSERT INTO world_actor_abilities (actor_id, ability_id, ability_name_snapshot)
             VALUES ($1, $2, $3)
             ON CONFLICT (actor_id, ability_id) DO NOTHING
             RETURNING id, actor_id, ability_id, ability_name_snapshot, created_at, updated_at,
                       staged_id, prepared, granted_by, uses_max, uses_used, recharge, choice,
                       details, attack",
            actor_id,
            ability_id,
            ability_name,
        )
        .fetch_optional(&mut *conn)
        .await?;

        match inserted {
            Some(row) => Ok(row),
            None => {
                sqlx::query_as!(
                    ActorAbilityEntry,
                    "SELECT id, actor_id, ability_id, ability_name_snapshot, created_at,
                            updated_at, staged_id, prepared, granted_by, uses_max, uses_used,
                            recharge, choice, details, attack
                     FROM world_actor_abilities
                     WHERE actor_id = $1 AND ability_id = $2 LIMIT 1",
                    actor_id,
                    ability_id,
                )
                .fetch_one(&mut *conn)
                .await
            }
        }
    };
    let entry = attach
        .await
        .map_err(|_: sqlx::Error| Error::new("Failed to attach ability to actor"))?;

    // A freshly attached entry is never a tombstone, so redaction cannot
    // apply — pass `true` rather than re-deriving DM status.
    Ok(to_graphql(
        (entry, Some(classification), Some(gm_only)),
        true,
    ))
}

/// Testable core of `detach_ability_from_actor` (FR-023).
///
/// Deletes only the entry row — the ability itself is untouched.
pub async fn detach_ability_from_actor_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    entry_id: Uuid,
) -> GraphQLResult<bool> {
    let actor_id = sqlx::query_scalar!(
        "SELECT actor_id FROM world_actor_abilities WHERE id = $1 LIMIT 1",
        entry_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load known-ability entry"))?
    .ok_or_else(|| Error::new("Known-ability entry not found"))?;

    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

    sqlx::query!("DELETE FROM world_actor_abilities WHERE id = $1", entry_id)
        .execute(&state.pg)
        .await
        .map(|done| done.rows_affected() > 0)
        .map_err(|e| Error::new(format!("Failed to detach ability: {e}")))
}

#[derive(Default)]
pub struct ActorAbilityQuery;

#[async_graphql::Object]
impl ActorAbilityQuery {
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actor_abilities(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLActorAbilityEntry>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        actor_abilities_impl(state, auth_user.user_id, auth_user.is_admin, actor_id).await
    }
}

#[derive(Default)]
pub struct ActorAbilityMutation;

#[async_graphql::Object]
impl ActorAbilityMutation {
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn attach_ability_to_actor(
        &self,
        ctx: &Context<'_>,
        input: AttachAbilityToActorInput,
    ) -> GraphQLResult<GraphQLActorAbilityEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        attach_ability_to_actor_impl(state, auth_user.user_id, auth_user.is_admin, input).await
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn detach_ability_from_actor(
        &self,
        ctx: &Context<'_>,
        entry_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        detach_ability_from_actor_impl(state, auth_user.user_id, auth_user.is_admin, entry_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compendium::origin::ContentOrigin;
    use crate::graphql::mutations_abilities::{
        CreateAbilityInput, create_ability_impl, delete_ability_impl,
    };
    use crate::test_support::pg::*;
    use crate::test_support::test_app_state;

    fn make_actor(conn: &mut TestDb, world_id: Uuid, scene_id: Uuid, owner_id: Uuid) -> Uuid {
        conn.run(move |c| {
            Box::pin(async move {
                let id = Uuid::now_v7();
                let now = chrono::Utc::now().naive_utc();
                // Shown to players: these tests are about which of a known
                // NPC's abilities a player reads, not whether they may read
                // the NPC (`auth::npc_visibility`).
                sqlx::query!(
                    "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type,
                         game_system_id, label, created_by, owned_by, is_public, is_npc,
                         visible_to_players, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, 'character', 'generic', 'Test Villain', $5, $5,
                             false, true, true, $6, $6)",
                    ContentOrigin::Authored as ContentOrigin,
                    id,
                    world_id,
                    scene_id,
                    owner_id,
                    now,
                )
                .execute(c)
                .await
                .expect("insert test actor");
                id
            })
        })
    }

    fn grant_actor(conn: &mut TestDb, actor_id: Uuid, user_id: Uuid, level: &str) {
        let level = level.to_string();
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_actor_permissions (id, actor_id, user_id, level)
                     VALUES ($1, $2, $3, $4)",
                    Uuid::now_v7(),
                    actor_id,
                    user_id,
                    level,
                )
                .execute(c)
                .await
                .expect("grant actor permission");
            })
        })
    }

    fn ability_input(world_id: Uuid, name: &str) -> CreateAbilityInput {
        CreateAbilityInput {
            world_id,
            name: name.to_string(),
            description: None,
            classification: "spell".to_string(),
            grade: None,
            gm_only: None,
        }
    }

    /// FR-022, the load-bearing rule: permission follows the ACTOR, not the
    /// ability. Editor-on-actor + Viewer-on-ability succeeds; Owner-on-ability
    /// + Viewer-on-actor is rejected.
    #[tokio::test]
    async fn actor_ability_permission_follows_actor_not_ability() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let editor_id = insert_test_user(&mut conn);
        let viewer_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_world_member(&mut conn, world_id, editor_id, "Player");
        insert_test_world_member(&mut conn, world_id, viewer_id, "Player");
        let actor_id = make_actor(&mut conn, world_id, scene_id, owner_id);

        let ability =
            create_ability_impl(&state, owner_id, false, ability_input(world_id, "Fireball"))
                .await
                .unwrap();

        let mut conn = test_db();
        // editor: Editor on the ACTOR, nothing on the ability (=> Viewer).
        grant_actor(&mut conn, actor_id, editor_id, "Editor");
        // viewer: Owner on the ABILITY, nothing on the actor (=> Viewer).
        sqlx::query!(
            "INSERT INTO world_ability_permissions (id, ability_id, user_id, level)
             VALUES ($1, $2, $3, 'Owner')",
            Uuid::now_v7(),
            ability.id,
            viewer_id,
        )
        .execute(&state.pg)
        .await
        .unwrap();

        attach_ability_to_actor_impl(
            &state,
            editor_id,
            false,
            AttachAbilityToActorInput {
                actor_id,
                ability_id: ability.id,
            },
        )
        .await
        .expect("Editor on the actor may attach an ability they only view");

        let err = attach_ability_to_actor_impl(
            &state,
            viewer_id,
            false,
            AttachAbilityToActorInput {
                actor_id,
                ability_id: ability.id,
            },
        )
        .await
        .expect_err("Owner on the ability must NOT grant attach rights on the actor");
        assert!(err.message.contains("sufficient permission"));
    }

    /// FR-021: re-attaching is a no-op returning the existing entry.
    #[tokio::test]
    async fn attaching_same_ability_twice_is_a_noop() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = make_actor(&mut conn, world_id, scene_id, owner_id);

        let ability =
            create_ability_impl(&state, owner_id, false, ability_input(world_id, "Cleave"))
                .await
                .unwrap();
        let input = AttachAbilityToActorInput {
            actor_id,
            ability_id: ability.id,
        };

        let first = attach_ability_to_actor_impl(&state, owner_id, false, input.clone())
            .await
            .unwrap();
        let second = attach_ability_to_actor_impl(&state, owner_id, false, input)
            .await
            .expect("re-attaching must be a no-op, not an error");

        assert_eq!(first.id, second.id, "the same entry must be returned");
        assert_eq!(
            actor_abilities_impl(&state, owner_id, false, actor_id)
                .await
                .unwrap()
                .len(),
            1,
            "no duplicate row"
        );
    }

    /// Neither the FKs nor the UNIQUE constraint prevent a cross-world
    /// reference — it needs an explicit guard.
    #[tokio::test]
    async fn attaching_cross_world_ability_is_rejected() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_a = insert_test_world(&mut conn, owner_id);
        let world_b = insert_test_world(&mut conn, owner_id);
        let scene_a = insert_test_scene(&mut conn, world_a, owner_id);
        let actor_id = make_actor(&mut conn, world_a, scene_a, owner_id);

        let foreign = create_ability_impl(&state, owner_id, false, ability_input(world_b, "Alien"))
            .await
            .unwrap();

        let err = attach_ability_to_actor_impl(
            &state,
            owner_id,
            false,
            AttachAbilityToActorInput {
                actor_id,
                ability_id: foreign.id,
            },
        )
        .await
        .expect_err("an ability from another world must be rejected");
        assert!(err.message.contains("different world"));
    }

    /// FR-023: deleting an ability tombstones the entry instead of blocking.
    #[tokio::test]
    async fn deleting_an_ability_tombstones_actor_entries_instead_of_blocking() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = make_actor(&mut conn, world_id, scene_id, owner_id);

        let ability =
            create_ability_impl(&state, owner_id, false, ability_input(world_id, "Doomed"))
                .await
                .unwrap();
        attach_ability_to_actor_impl(
            &state,
            owner_id,
            false,
            AttachAbilityToActorInput {
                actor_id,
                ability_id: ability.id,
            },
        )
        .await
        .unwrap();

        // The delete must succeed despite the actor knowing it.
        assert!(
            delete_ability_impl(&state, owner_id, false, ability.id)
                .await
                .expect("deletion must not be blocked by an actor knowing the ability")
        );

        let entries = actor_abilities_impl(&state, owner_id, false, actor_id)
            .await
            .unwrap();
        assert_eq!(entries.len(), 1, "the entry survives as a tombstone");
        assert_eq!(entries[0].ability_id, None, "its reference is nulled");
        assert_eq!(
            entries[0].ability_name, "Doomed",
            "the DM still sees the name snapshot"
        );
        assert_eq!(entries[0].classification, None);
    }

    /// A tombstone carries no `gm_only` flag to consult, so a non-DM must not
    /// see its name at all — otherwise deleting a GM-only ability would leak
    /// the very name that was being hidden. Fails closed: every tombstone
    /// reads REDACTED to a player, secret or not.
    #[tokio::test]
    async fn tombstoned_ability_names_are_redacted_for_non_dms() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let actor_id = make_actor(&mut conn, world_id, scene_id, owner_id);
        grant_actor(&mut conn, actor_id, player_id, "Viewer");

        // A GM-only ability the player could never see while it existed...
        let mut secret_input = ability_input(world_id, "Soul Harvest");
        secret_input.gm_only = Some(true);
        let secret = create_ability_impl(&state, owner_id, false, secret_input)
            .await
            .unwrap();
        // ...and an ordinary one.
        let open = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Cleave"))
            .await
            .unwrap();

        for ability_id in [secret.id, open.id] {
            attach_ability_to_actor_impl(
                &state,
                owner_id,
                false,
                AttachAbilityToActorInput {
                    actor_id,
                    ability_id,
                },
            )
            .await
            .unwrap();
            delete_ability_impl(&state, owner_id, false, ability_id)
                .await
                .unwrap();
        }

        let player_view = actor_abilities_impl(&state, player_id, false, actor_id)
            .await
            .unwrap();
        assert_eq!(player_view.len(), 2, "tombstones stay listed");
        for entry in &player_view {
            assert_eq!(
                entry.ability_name, REDACTED_ABILITY_NAME,
                "a player must not see any tombstoned ability's name"
            );
        }
        assert!(
            !player_view
                .iter()
                .any(|e| e.ability_name.contains("Soul Harvest")),
            "the deleted GM-only ability's name must not leak"
        );

        // The DM still sees the real names — redaction is for players only.
        let dm_view = actor_abilities_impl(&state, owner_id, false, actor_id)
            .await
            .unwrap();
        let dm_names: Vec<&str> = dm_view.iter().map(|e| e.ability_name.as_str()).collect();
        assert!(dm_names.contains(&"Soul Harvest"));
        assert!(dm_names.contains(&"Cleave"));
    }

    /// FR-023/FR-024b: a non-DM's list silently omits GM-only abilities.
    #[tokio::test]
    async fn gm_only_abilities_are_omitted_from_a_non_dms_known_list() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let actor_id = make_actor(&mut conn, world_id, scene_id, owner_id);
        grant_actor(&mut conn, actor_id, player_id, "Viewer");

        let open = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Cleave"))
            .await
            .unwrap();
        let mut secret_input = ability_input(world_id, "Soul Harvest");
        secret_input.gm_only = Some(true);
        let secret = create_ability_impl(&state, owner_id, false, secret_input)
            .await
            .unwrap();

        for ability_id in [open.id, secret.id] {
            attach_ability_to_actor_impl(
                &state,
                owner_id,
                false,
                AttachAbilityToActorInput {
                    actor_id,
                    ability_id,
                },
            )
            .await
            .unwrap();
        }

        let dm_view = actor_abilities_impl(&state, owner_id, false, actor_id)
            .await
            .unwrap();
        assert_eq!(dm_view.len(), 2, "the DM sees both");

        let player_view = actor_abilities_impl(&state, player_id, false, actor_id)
            .await
            .unwrap();
        assert_eq!(
            player_view.len(),
            1,
            "the player must not see the GM-only ability"
        );
        assert_eq!(player_view[0].ability_name, "Cleave");
        assert!(
            !player_view.iter().any(|e| e.ability_name == "Soul Harvest"),
            "no trace of the hidden ability may appear"
        );
    }

    /// US3 scenario 6: detaching removes the entry, not the ability.
    #[tokio::test]
    async fn detaching_does_not_delete_the_ability() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = make_actor(&mut conn, world_id, scene_id, owner_id);

        let ability =
            create_ability_impl(&state, owner_id, false, ability_input(world_id, "Keeper"))
                .await
                .unwrap();
        let entry = attach_ability_to_actor_impl(
            &state,
            owner_id,
            false,
            AttachAbilityToActorInput {
                actor_id,
                ability_id: ability.id,
            },
        )
        .await
        .unwrap();

        assert!(
            detach_ability_from_actor_impl(&state, owner_id, false, entry.id)
                .await
                .unwrap()
        );

        assert!(
            actor_abilities_impl(&state, owner_id, false, actor_id)
                .await
                .unwrap()
                .is_empty(),
            "the entry is gone"
        );
        // ...but the ability itself still exists in the world catalog.
        crate::graphql::queries::ability::ability_impl(&state, owner_id, false, ability.id)
            .await
            .expect("detaching must not delete the ability");
    }
}
