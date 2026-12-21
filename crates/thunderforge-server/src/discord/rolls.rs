//! Rolls asked from Discord (spec 123 T042, US7, FR-050 to FR-053,
//! research D6).
//!
//! `/roll <expression> [secret-to-gm]` and `/check <name> [advantage]` are
//! decided as the person who linked the Discord account, through the app's
//! own functions: `roll_dice_from_impl` and `roll_check_from_impl` (which
//! roll through `roll_and_settle_pg`), and `make_attack_from_pg` for an
//! attack. Each roll is recorded once, with `source = 'discord'`, and shown
//! on the table as any roll is; the channel hears it through the world's
//! post choices (`post_sources`), never through this reply.
//!
//! - The channel names the world: a request from a channel no registered
//!   world uses is refused (`channel_not_bound`).
//! - The character rolled as is the one the person claimed in that world;
//!   with none, a formula is rolled as themselves, and a check or an attack
//!   is refused (`no_character`).
//! - An attack is made only when that character has a token on the world's
//!   active scene (`not_on_scene`).
//! - `secret-to-gm` is a roll for the Game Master's eyes. A player cannot
//!   roll for the Game Master only from Discord, and a Game Master's rolls
//!   behind the screen are made in the app (research D6).
//! - Membership, the pause and the person's rights are asked when the
//!   request is decided, never when it was asked; refusals are told only to
//!   the person who asked, and record nothing.
//!
//! No connection is held while the app's functions run: each takes its own
//! (a nested checkout starves the pool, spec 109).

use rand::SeedableRng;
use thunderforge_canvas_core::roll_facets::Advantage as SheetAdvantage;
use thunderforge_discord_protocol::{Advantage, CheckBody, Outcome, RefusalReason, RollBody};
use uuid::Uuid;

use super::Refusal;
use super::requests::Request;
use crate::graphql::mutations_roll::{RollDiceInput, roll_dice_from_impl};
use crate::graphql::mutations_roll_check::{checks_for_system, roll_check_from_impl};
use crate::graphql::types::{GraphQLRollResolution, RollResultKind, RollVisibility};
use crate::rolls::facets::RollSource;
use crate::state::AppState;

/// Said to a Game Master who asks for a secret roll from Discord.
pub const GM_SECRET_IN_APP: &str =
    "A Game Master's rolls behind the screen are made in ThunderForge, not in Discord.";

/// Who is rolling, where, as what.
#[derive(Debug, Clone)]
pub struct Table {
    pub user_id: Uuid,
    pub world_id: Uuid,
    pub system_id: Option<String>,
    pub runs_the_world: bool,
    /// The character they claimed in this world, and its name.
    pub character: Option<(Uuid, String)>,
    /// That character's token on the world's active scene.
    pub token_on_active_scene: Option<Uuid>,
}

/// The world this request's channel speaks for, the person it acts for and
/// what they may roll as. Every refusal here is one the app would make.
pub async fn table_for(state: &AppState, request: &Request) -> Result<Table, Refusal> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    let user_id = super::identity::resolve(&mut conn, &request.discord_user_id).await?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM discord_registrations
         WHERE channel_id = $1 AND guild_id = $2 AND state = 'registered'",
        request.channel_id.as_deref().unwrap_or_default(),
        request.guild_id.as_deref().unwrap_or_default(),
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(Refusal::Refused(RefusalReason::ChannelNotBound))?;
    if crate::auth::world_membership::require_world_member_pg(&mut conn, user_id, world_id)
        .await
        .is_err()
    {
        return Err(RefusalReason::NotMember.into());
    }
    if crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id)
        .await
        .is_err()
    {
        return Err(RefusalReason::Paused.into());
    }
    let runs_the_world =
        crate::auth::world_membership::actor_in_world_pg(&mut conn, user_id, false, world_id)
            .await
            .runs_the_world();
    let system_id =
        sqlx::query_scalar!("SELECT game_system_id FROM worlds WHERE id = $1", world_id)
            .fetch_one(&mut *conn)
            .await?;
    let character = sqlx::query!(
        "SELECT a.id, a.label FROM world_actor_claims c
         JOIN world_members m ON m.id = c.world_member_id
         JOIN world_actors a ON a.id = c.actor_id
         WHERE m.world_id = $1 AND m.user_id = $2
         LIMIT 1",
        world_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|row| (row.id, row.label));
    let token_on_active_scene = match &character {
        Some((actor_id, _)) => {
            sqlx::query_scalar!(
                "SELECT t.token_id FROM tokens t
                 JOIN worlds w ON w.active_scene_id = t.scene_id
                 WHERE w.id = $1 AND t.actor_id = $2
                 ORDER BY t.token_id
                 LIMIT 1",
                world_id,
                actor_id,
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        None => None,
    };
    Ok(Table {
        user_id,
        world_id,
        system_id,
        runs_the_world,
        character,
        token_on_active_scene,
    })
}

/// The answer to the person who rolled: the whole roll, privately.
fn rolled_text(label: Option<&str>, resolution: &GraphQLRollResolution) -> String {
    let dice: Vec<String> = resolution
        .dice
        .iter()
        .map(|die| {
            if die.kept {
                die.final_value.to_string()
            } else {
                format!("~~{}~~", die.final_value)
            }
        })
        .collect();
    let total = match resolution.result_kind {
        RollResultKind::SuccessCount => {
            let n = resolution.result_value as i64;
            if n == 1 {
                "1 success".to_owned()
            } else {
                format!("{n} successes")
            }
        }
        RollResultKind::Total => {
            let v = resolution.result_value;
            if v.fract() == 0.0 {
                format!("{}", v as i64)
            } else {
                format!("{v}")
            }
        }
    };
    let what = match label {
        Some(label) => format!("{label}: {}", resolution.formula),
        None => resolution.formula.clone(),
    };
    format!("You rolled {what} [{}] = {total}", dice.join(", "))
}

/// A refusal the app's function gave, in its own (player-safe) words.
fn app_refused(error: async_graphql::Error) -> Refusal {
    Refusal::Said(RefusalReason::Invalid, error.message)
}

fn rng() -> rand::rngs::StdRng {
    rand::rngs::StdRng::from_rng(&mut rand::rng())
}

/// `/roll <expression> [secret-to-gm]`.
pub async fn roll(
    state: &AppState,
    request: &Request,
    body: &RollBody,
) -> Result<Outcome, Refusal> {
    let table = table_for(state, request).await?;
    if body.secret_to_gm && table.runs_the_world {
        return Err(Refusal::Said(
            RefusalReason::Invalid,
            GM_SECRET_IN_APP.to_owned(),
        ));
    }
    let visibility = if body.secret_to_gm {
        RollVisibility::GmEyes
    } else {
        RollVisibility::Everyone
    };
    let input = RollDiceInput {
        world_id: table.world_id,
        formula: body.expression.clone(),
        bindings: None,
        visibility: Some(visibility),
        label: None,
        // Said as their character where it stands on the active scene.
        speaker_token_id: table.token_on_active_scene,
    };
    let resolution =
        roll_dice_from_impl(state, table.user_id, input, RollSource::Discord, &mut rng())
            .await
            .map_err(app_refused)?;
    let mut text = rolled_text(None, &resolution);
    if body.secret_to_gm {
        text.push_str(" (for the GM's eyes)");
    }
    Ok(Outcome::done(text, true))
}

/// A check the world's system declares, by its label or id.
fn find_check(state: &AppState, system_id: &str, name: &str) -> Option<String> {
    let wanted = name.trim();
    checks_for_system(&state.directories.systems_dir, system_id)
        .into_iter()
        .find(|c| c.label.eq_ignore_ascii_case(wanted) || c.id.eq_ignore_ascii_case(wanted))
        .map(|c| c.id)
}

/// An ability or item of `actor_id` named `name`.
async fn find_attack(
    state: &AppState,
    actor_id: Uuid,
    name: &str,
) -> Result<Option<(Option<Uuid>, Option<Uuid>)>, sqlx::Error> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    let found = sqlx::query!(
        r#"SELECT a.id AS "id!", true AS "ability!" FROM world_actor_abilities aa
           JOIN world_abilities a ON a.id = aa.ability_id
           WHERE aa.actor_id = $1 AND lower(a.name) = lower($2)
           UNION ALL
           SELECT i.id AS "id!", false AS "ability!" FROM world_actor_inventory inv
           JOIN world_items i ON i.id = inv.item_id
           WHERE inv.actor_id = $1 AND lower(i.name) = lower($2)
           LIMIT 1"#,
        actor_id,
        name.trim(),
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(found.map(|row| {
        if row.ability {
            (Some(row.id), None)
        } else {
            (None, Some(row.id))
        }
    }))
}

fn sheet_advantage(advantage: Advantage) -> SheetAdvantage {
    match advantage {
        Advantage::Normal => SheetAdvantage::Normal,
        Advantage::Advantage => SheetAdvantage::Advantage,
        Advantage::Disadvantage => SheetAdvantage::Disadvantage,
    }
}

/// `/check <name> [advantage]`: one of the claimed character's checks,
/// saves or attacks.
pub async fn check(
    state: &AppState,
    request: &Request,
    body: &CheckBody,
) -> Result<Outcome, Refusal> {
    let table = table_for(state, request).await?;
    let Some((actor_id, character)) = table.character.clone() else {
        return Err(RefusalReason::NoCharacter.into());
    };
    let advantage = sheet_advantage(body.advantage);

    if let Some(check_id) = table
        .system_id
        .as_deref()
        .and_then(|system| find_check(state, system, &body.name))
    {
        let resolution = roll_check_from_impl(
            state,
            table.user_id,
            false,
            table.world_id,
            actor_id,
            check_id,
            advantage,
            RollSource::Discord,
            &mut rng(),
        )
        .await
        .map_err(app_refused)?;
        return Ok(Outcome::done(
            format!(
                "{character}: {}",
                rolled_text(Some(body.name.trim()), &resolution)
            ),
            true,
        ));
    }

    let Some((ability_id, item_id)) = find_attack(state, actor_id, &body.name).await? else {
        return Err(Refusal::Said(
            RefusalReason::Invalid,
            format!(
                "{character} has no check or attack called \"{}\".",
                body.name.trim()
            ),
        ));
    };
    let Some(token) = table.token_on_active_scene else {
        return Err(RefusalReason::NotOnScene.into());
    };
    attack(state, &table, token, ability_id, item_id, advantage).await
}

async fn attack(
    state: &AppState,
    table: &Table,
    token: Uuid,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
    advantage: SheetAdvantage,
) -> Result<Outcome, Refusal> {
    use crate::combat::attack::{AttackRequest, Attacker, FightRefusal};
    let request = AttackRequest {
        attacker: Attacker::Token(token),
        ability_id,
        item_id,
        advantage,
        ..AttackRequest::default()
    };
    let mut conn = crate::db::acquire(&state.pg).await?;
    let made = crate::combat::attack::make_attack_from_pg(
        &mut conn,
        &state.directories.systems_dir,
        table.user_id,
        false,
        &request,
        RollSource::Discord,
        &mut rng(),
    )
    .await
    .map_err(|refusal| match refusal {
        FightRefusal::Paused(_) => Refusal::Refused(RefusalReason::Paused),
        FightRefusal::Failed(_) => Refusal::Refused(RefusalReason::Unavailable),
        other => Refusal::Said(RefusalReason::Invalid, other.message()),
    })?;
    super::post_sources::attacks_made(&mut conn, state, made.world_id, &made.attack_ids).await;
    let roll_ids: Vec<Uuid> = sqlx::query!(
        "SELECT to_hit_roll_id, damage_roll_id FROM world_attacks WHERE id = ANY($1)",
        &made.attack_ids
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .flat_map(|r| [r.to_hit_roll_id, r.damage_roll_id])
    .flatten()
    .collect();
    let rolls = super::post_sources::roll_facts(&mut conn, made.world_id, &roll_ids).await?;
    let lines: Vec<String> = rolls.iter().map(super::post_sources::roll_line).collect();
    Ok(Outcome::done(lines.join("\n"), true))
}
