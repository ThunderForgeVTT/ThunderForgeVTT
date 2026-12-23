//! Spec 036 US3b (FR-035 to FR-037), and the guard that keeps the shape.
//!
//! Two halves. The substitution itself is tested without a database, because
//! "the server chose these numbers" is the claim the whole feature rests on
//! and it should be assertable directly. Everything about refusal is tested
//! against a real one, because a refusal that leaves a row behind is the
//! failure worth catching.

use super::*;

use thunderforge_canvas_core::system_rules::{
    DeclaredValue, DeclaredValueKind, DeclaredValues, Origin,
};

use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::{db_sync, test_app_state};

/// The repository root, so a test reads the packs that actually ship rather
/// than a fixture written to agree with them.
fn repo_root() -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root should exist")
        .to_string_lossy()
        .into_owned()
}

fn packs() -> String {
    std::path::Path::new(&repo_root())
        .join("packs/systems")
        .to_string_lossy()
        .into_owned()
}

/// `test_app_state` points its directories at a temp dir, which has no packs
/// in it. A check is content, so a test about checks needs the real ones.
pub(crate) fn state_with_real_packs() -> AppState {
    let mut state = test_app_state();
    state.directories = crate::config::Directories::from(repo_root());
    state
}

/// Deterministic RNG, same shape as `mutations_roll.rs`'s — a real roll comes
/// only from the resolver method, never from a test.
pub(crate) struct StepRng(pub(crate) u64);

impl rand::TryRng for StepRng {
    type Error = std::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        self.0 = self.0.wrapping_add(1);
        Ok(self.0 as u32)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(self.try_next_u32()? as u64)
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        for b in dest.iter_mut() {
            *b = self.try_next_u32()? as u8;
        }
        Ok(())
    }
}

fn check(id: &str, formula: &str, bindings: &[(&str, &str)]) -> CheckDeclaration {
    CheckDeclaration {
        id: id.to_string(),
        label: id.to_string(),
        group: None,
        formula: formula.to_string(),
        bindings: bindings
            .iter()
            .map(|(placeholder, value_id)| {
                (
                    placeholder.to_string(),
                    CheckBinding::Value {
                        id: value_id.to_string(),
                    },
                )
            })
            .collect(),
    }
}

fn value(id: &str, kind: DeclaredValueKind) -> DeclaredValue {
    DeclaredValue {
        id: id.to_string(),
        label: id.to_string(),
        abbreviation: None,
        value: kind,
        group: None,
        group_label: None,
        headline: false,
        origin: Origin::Derived,
    }
}

// ---------------------------------------------------------------------------
// The substitution, without a database
// ---------------------------------------------------------------------------

/// FR-035: the number in the roll came off the actor, and the caller never
/// named it.
#[test]
fn a_binding_takes_its_number_from_the_actor() {
    let values = DeclaredValues::new(vec![value("armsMod", DeclaredValueKind::Integer(3))]);
    let bindings = bindings_for_check(
        &check("arms", "1d20 + MODIFIER", &[("MODIFIER", "armsMod")]),
        &values,
    )
    .expect("a declared value is bindable");

    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].name, "MODIFIER");
    assert_eq!(bindings[0].value, 3.0);
}

/// A negative modifier is a number like any other — the case a "treat absence
/// as zero" shortcut gets right by accident and gets wrong the moment a
/// character is actually bad at something.
#[test]
fn a_negative_modifier_survives_intact() {
    let values = DeclaredValues::new(vec![value("armsMod", DeclaredValueKind::Integer(-2))]);
    let bindings = bindings_for_check(
        &check("arms", "1d20 + MODIFIER", &[("MODIFIER", "armsMod")]),
        &values,
    )
    .unwrap();
    assert_eq!(bindings[0].value, -2.0);
}

/// An unfilled sheet is the absence of a number, not the number nought. The
/// refusal names the identifier so a Game Master can see which square is empty.
#[test]
fn a_missing_value_refuses_rather_than_rolling_against_zero() {
    let err = bindings_for_check(
        &check("arms", "1d20 + MODIFIER", &[("MODIFIER", "armsMod")]),
        &DeclaredValues::default(),
    )
    .expect_err("a check whose input is absent cannot be rolled");
    assert!(err.contains("armsMod"), "the refusal should name it: {err}");
}

/// A Fate ladder rung is text and a Cypher damage track is a position. Neither
/// is a number, and neither is silently coerced into one.
#[test]
fn a_value_that_is_not_a_number_refuses() {
    let values = DeclaredValues::new(vec![value(
        "rung",
        DeclaredValueKind::Text("Great".to_string()),
    )]);
    let err = bindings_for_check(
        &check("ladder", "4dF + MODIFIER", &[("MODIFIER", "rung")]),
        &values,
    )
    .expect_err("text is not a modifier");
    assert!(err.contains("rung"));
}

/// A pool's number is its current value, which `as_integer` already settled;
/// this check confirms the check path inherits that answer rather than
/// inventing a second one.
#[test]
fn a_pool_binds_to_its_current_value() {
    let values = DeclaredValues::new(vec![value(
        "stress",
        DeclaredValueKind::Fraction {
            current: 2,
            max: Some(6),
        },
    )]);
    let bindings = bindings_for_check(
        &check("s", "2d6 + MODIFIER", &[("MODIFIER", "stress")]),
        &values,
    )
    .unwrap();
    assert_eq!(bindings[0].value, 2.0);
}

/// A flat check binds nothing and is complete.
#[test]
fn a_check_with_no_bindings_needs_nothing_from_the_actor() {
    let bindings =
        bindings_for_check(&check("flat", "2d6", &[]), &DeclaredValues::default()).unwrap();
    assert!(bindings.is_empty());
}

// ---------------------------------------------------------------------------
// The shipped packs
// ---------------------------------------------------------------------------

/// FR-037, measured against the packs themselves rather than a list here: at
/// least one system declares checks and at least one declares none, and both
/// are read without complaint.
#[test]
fn every_shipped_pack_either_declares_usable_checks_or_none_at_all() {
    let systems: Vec<String> = std::fs::read_dir(packs())
        .expect("the bundled packs should be readable")
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(systems.len() > 1, "there should be several bundled packs");

    let mut with_checks = 0;
    let mut without_checks = 0;
    for system in &systems {
        let checks = checks_for_system(&packs(), system);
        if checks.is_empty() {
            without_checks += 1;
            continue;
        }
        with_checks += 1;

        let mut seen = std::collections::BTreeSet::new();
        for check in &checks {
            assert!(
                seen.insert(check.id.clone()),
                "'{}' declares '{}' twice",
                system,
                check.id
            );
            assert!(!check.label.is_empty(), "a check needs a label to offer");

            // Every declared formula must parse, and every placeholder in it
            // must be bound. This is the check the canvas-core crate cannot
            // make — it does not depend on the dice crate — and it is the one
            // that would catch a pack shipping a button nobody can press.
            let formula = thunderforge_dice::DiceFormula::parse(&check.formula)
                .unwrap_or_else(|e| panic!("'{}' check '{}': {e}", system, check.id));

            let bindings: std::collections::HashMap<String, f64> = check
                .bindings
                .keys()
                .map(|name| (name.clone(), 1.0))
                .collect();
            let mut rng = StepRng(7);
            thunderforge_dice::resolve(&formula, &bindings, &mut rng).unwrap_or_else(|e| {
                panic!(
                    "'{}' check '{}' does not resolve with its own bindings: {e}",
                    system, check.id
                )
            });
        }
    }

    assert!(with_checks >= 1, "at least one pack should declare checks");
    assert!(
        without_checks >= 1,
        "a pack declaring none must remain valid — FR-037"
    );
}

/// The 5e block is generated from the abilities and skills the pack already
/// declares, and every binding names a value that pack's own rules publish.
/// A transcription error here is a button that refuses at a table.
#[tokio::test]
async fn the_5e_checks_bind_only_to_values_that_system_actually_publishes() {
    let checks = checks_for_system(&packs(), "dnd5e");
    assert_eq!(
        checks.len(),
        30,
        "six abilities, six saving throws and eighteen skills"
    );

    let slots = ActorSlots {
        ability_data: Some(serde_json::json!({
            "strength": 10, "dexterity": 16, "constitution": 14,
            "intelligence": 8, "wisdom": 12, "charisma": 7
        })),
        resource_data: Some(serde_json::json!({ "current_hp": 22, "max_hp": 38 })),
        proficiency_data: Some(serde_json::json!({
            "skill_proficiencies": ["stealth"],
            "saving_throw_proficiencies": ["dexterity"]
        })),
        trait_data: Some(serde_json::json!({ "level": 5 })),
    };
    let values = DeclaredValues::new(declared_values_for_actor(&packs(), "dnd5e", &slots));

    for check in &checks {
        bindings_for_check(check, &values)
            .unwrap_or_else(|e| panic!("check '{}' cannot be rolled: {e}", check.id));
    }

    // And the number really is the one the ruleset derived, not a guess:
    // dexterity 16 is +3, and the sheet never said so.
    let dexterity = checks.iter().find(|c| c.id == "dexterity").unwrap();
    assert_eq!(
        bindings_for_check(dexterity, &values).unwrap()[0].value,
        3.0
    );
}

// ---------------------------------------------------------------------------
// The mutation, against a database
// ---------------------------------------------------------------------------

/// Sets up a world playing `system_id`, with one actor whose sheet is filled
/// in. Returns the owner, the world and the actor.
pub(crate) fn world_with_actor(_state: &AppState, system_id: &str) -> (Uuid, Uuid, Uuid) {
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let system = system_id.to_string();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET game_system_id = $2 WHERE id = $1",
                world_id,
                system,
            )
            .execute(c)
            .await
            .unwrap();
        })
    });
    let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
    let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id);

    let now = chrono::Utc::now().naive_utc();
    let system = system_id.to_string();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_actor_system_data
                     (id, actor_id, game_system_id, ability_data, proficiency_data, trait_data,
                      created_by, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $8)",
                Uuid::now_v7(),
                actor_id,
                system,
                serde_json::json!({
                    "strength": 10, "dexterity": 16, "constitution": 14,
                    "intelligence": 8, "wisdom": 12, "charisma": 7
                }),
                serde_json::json!({
                    "skill_proficiencies": ["stealth"]
                }),
                serde_json::json!({ "level": 5 }),
                owner_id,
                now,
            )
            .execute(c)
            .await
            .unwrap();
        })
    });

    (owner_id, world_id, actor_id)
}

fn roll_count(_state: &AppState, world_id: Uuid) -> i64 {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM world_roll_records WHERE world_id = $1"#,
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    })
}

/// Every roll this world recorded.
fn rolls_of(world_id: Uuid) -> Vec<crate::models::RollRecord> {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_as!(
                crate::models::RollRecord,
                r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                      result_value, created_at, outcome, visibility, label, revealed_at,
                      revealed_by, actor_id, roll_kind, check_id,
                      facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                      speaker_token_id, speaker_label
                   FROM world_roll_records WHERE world_id = $1"#,
                world_id
            )
            .fetch_all(c)
            .await
            .unwrap()
        })
    })
}

/// FR-036: the record a sheet-rolled check leaves is an ordinary roll record —
/// same table, same triggering user, carrying the formula the *system*
/// declared and the bindings the *server* resolved.
#[tokio::test]
async fn a_check_rolled_from_a_sheet_is_recorded_exactly_as_a_roll_is() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");

    let mut rng = StepRng(11);
    let resolution = roll_check_impl(
        &state,
        owner_id,
        false,
        world_id,
        actor_id,
        "dexterity".to_string(),
        Advantage::Normal,
        &mut rng,
    )
    .await
    .expect("the actor's owner may roll their check");

    assert_eq!(resolution.dice.len(), 1, "5e checks roll one d20");

    let records = rolls_of(world_id);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].triggered_by, owner_id);
    assert!(
        records[0].formula.contains("d20"),
        "the recorded formula is the system's: {}",
        records[0].formula
    );
    // Dexterity 16 is +3, and no client said so.
    let bindings = records[0].bindings.clone().expect("bindings are recorded");
    assert_eq!(bindings["MODIFIER"], serde_json::json!(3.0));
}

/// An unknown id is refused, and — the point of the test — it is refused as an
/// id rather than evaluated as a formula. `"1d20+100"` is a valid formula and
/// a client passing it must get nothing.
#[tokio::test]
async fn an_unknown_check_id_is_never_treated_as_a_formula() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");

    for candidate in ["1d20+100", "not_a_check", "", "dexterity "] {
        let mut rng = StepRng(3);
        let err = roll_check_impl(
            &state,
            owner_id,
            false,
            world_id,
            actor_id,
            candidate.to_string(),
            Advantage::Normal,
            &mut rng,
        )
        .await
        .expect_err("only a declared check id may be rolled");
        assert!(
            err.message.contains("no such check"),
            "refused as an id, not parsed: {}",
            err.message
        );
    }

    assert_eq!(
        roll_count(&state, world_id),
        0,
        "a refused check leaves no record anywhere"
    );
}

/// A sheet is not a permission bypass: a world member with no permission on
/// this actor is refused by the same function that refuses them anywhere else,
/// and nothing is rolled.
#[tokio::test]
async fn a_member_without_permission_on_the_actor_is_refused() {
    let state = state_with_real_packs();
    let (_owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");

    let mut conn = test_db();
    let bystander = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, bystander, "Player");

    let mut rng = StepRng(5);
    let result = roll_check_impl(
        &state,
        bystander,
        false,
        world_id,
        actor_id,
        "dexterity".to_string(),
        Advantage::Normal,
        &mut rng,
    )
    .await;

    assert!(result.is_err(), "a Viewer may not roll this actor's check");
    assert_eq!(roll_count(&state, world_id), 0);
}

/// An actor id from another world cannot be rolled into a world the caller
/// happens to belong to.
#[tokio::test]
async fn an_actor_from_another_world_is_refused() {
    let state = state_with_real_packs();
    let (owner_id, world_id, _actor_id) = world_with_actor(&state, "dnd5e");
    let (_other_owner, _other_world, other_actor) = world_with_actor(&state, "dnd5e");

    let mut rng = StepRng(9);
    let err = roll_check_impl(
        &state,
        owner_id,
        false,
        world_id,
        other_actor,
        "dexterity".to_string(),
        Advantage::Normal,
        &mut rng,
    )
    .await
    .expect_err("an actor belongs to one world");
    assert!(err.message.contains("not in this world"));
    assert_eq!(roll_count(&state, world_id), 0);
}

/// FR-037 through the mutation: a world whose system declares no checks offers
/// none and rolls none.
#[tokio::test]
async fn a_system_declaring_no_checks_offers_none_through_the_mutation() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "fate_core");

    assert!(
        checks_for_system(&packs(), "fate_core").is_empty(),
        "this test is only meaningful while that pack declares none"
    );

    let mut rng = StepRng(13);
    let err = roll_check_impl(
        &state,
        owner_id,
        false,
        world_id,
        actor_id,
        "ladder".to_string(),
        Advantage::Normal,
        &mut rng,
    )
    .await
    .expect_err("a system with no checks has none to roll");
    assert!(err.message.contains("no such check"));
    assert_eq!(roll_count(&state, world_id), 0);
}

// ---------------------------------------------------------------------------
// The schema guard
// ---------------------------------------------------------------------------

/// The shape of the API is the enforcement, so it is asserted against the
/// rendered schema rather than trusted to review — same guard as
/// `mutations_instance_access.rs`'s.
///
/// A field taking a formula would make every other rule in this module
/// decorative: a client that can name a formula has decided what the check is.
/// There is no argument by which it could, and this is what says so.
#[test]
fn the_schema_offers_a_check_by_name_and_no_way_to_name_a_roll() {
    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish();
    let sdl = schema.sdl();

    for field in [
        "rollCheck(worldId: UUID!, actorId: UUID!, checkId: String!, advantage: Advantage = NORMAL)",
        "systemChecks(worldId: UUID!)",
    ] {
        assert!(
            sdl.contains(field),
            "`{field}` must be reachable from the root"
        );
    }

    // Matched against the field *declaration* — SDL indents fields with a tab
    // — rather than anywhere in the text, because the doc comment above this
    // field says in prose that there is no formula argument and async_graphql
    // emits doc comments as descriptions.
    let declaration = sdl
        .lines()
        .find(|line| line.trim_start().starts_with("rollCheck("))
        .expect("rollCheck must be declared");
    for forbidden in ["formula", "bindings", "value", "result", "total"] {
        assert!(
            !declaration.to_ascii_lowercase().contains(forbidden),
            "`rollCheck` must take no {forbidden} argument: {declaration}"
        );
    }

    // And the checks a sheet is offered carry no formula either — a client
    // that can read the roll is one step from performing it.
    assert!(
        !sdl.contains("type SystemCheck") || !sdl.contains("\tformula: String!"),
        "a published check names itself and does not publish its dice"
    );
}

/// Spec 067 FR-032: an adjudicator that says back what it was shown.
fn echo(
    facts: &thunderforge_canvas_core::system_contribution::RollFacts<'_>,
    context: &serde_json::Value,
) -> Option<RollOutcome> {
    Some(RollOutcome {
        verdict: thunderforge_canvas_core::system_contribution::Verdict::Tie,
        label: format!(
            "{} {:?} {} {}",
            facts.check, facts.dice, facts.total, context["inspiration"]
        ),
    })
}

/// A manifest check's adjudicator is shown the check's id, the dice that
/// counted, the total, and what this world plays by — the stored answer where
/// there is one and the declared default where there is not.
#[tokio::test]
async fn a_checks_adjudicator_is_shown_the_roll_and_the_worlds_settings() {
    use thunderforge_dice::{DieOutcome, DieSides, ResolutionKind};

    let state = test_app_state();
    let mut db = test_db();
    let owner_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, owner_id);
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();

    let declarations = || world_system_settings::declarations_for_system(&packs(), "dnd5e");
    assert!(
        declarations()
            .iter()
            .any(|setting| setting.id == "inspiration"),
        "5e declares the setting this test reads"
    );
    let die = |final_value: i64, kept: bool| DieOutcome {
        sides: DieSides::Numeric(20),
        rolls: vec![final_value],
        steps: vec![],
        kept,
        final_value,
        label: None,
    };
    let resolution = RollResolution {
        formula: "2d20kh1".to_string(),
        dice: vec![die(4, false), die(17, true)],
        kind: ResolutionKind::Total(17.0),
    };

    let by_default = judge_check_pg(
        &mut conn,
        echo,
        world_id,
        "dnd5e",
        declarations(),
        "strength",
        &resolution,
    )
    .await
    .expect("judged")
    .expect("the adjudicator answered");
    assert_eq!(by_default.label, "strength [17] 17 true");

    world_system_settings::write_pg(
        &mut conn,
        world_id,
        "dnd5e",
        "inspiration",
        &serde_json::json!(false),
        owner_id,
    )
    .await
    .expect("the setting stores");
    let once_set = judge_check_pg(
        &mut conn,
        echo,
        world_id,
        "dnd5e",
        declarations(),
        "strength",
        &resolution,
    )
    .await
    .expect("judged")
    .expect("the adjudicator answered");
    assert_eq!(once_set.label, "strength [17] 17 false");
}

// ---------------------------------------------------------------------------
// Spec 084 US1: advantage reaches the server as an argument.
// ---------------------------------------------------------------------------

fn only_roll(_state: &AppState, world_id: Uuid) -> crate::models::RollRecord {
    let mut rows = rolls_of(world_id);
    assert_eq!(rows.len(), 1, "one roll was made");
    rows.pop().unwrap()
}

async fn roll_with(
    state: &AppState,
    who: Uuid,
    world_id: Uuid,
    actor_id: Uuid,
    check_id: &str,
    advantage: Advantage,
) -> GraphQLResult<GraphQLRollResolution> {
    roll_check_impl(
        state,
        who,
        false,
        world_id,
        actor_id,
        check_id.to_string(),
        advantage,
        &mut StepRng(11),
    )
    .await
}

#[tokio::test]
async fn a_5e_check_with_advantage_rolls_two_d20s_and_says_what_it_was_for() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");
    let resolution = roll_with(
        &state,
        owner_id,
        world_id,
        actor_id,
        "stealth",
        Advantage::Advantage,
    )
    .await
    .expect("5e rolls with advantage");
    assert_eq!(resolution.dice.len(), 2, "advantage rolls two d20s");

    let row = only_roll(&state, world_id);
    assert_eq!(row.formula, "2d20kh1 + MODIFIER");
    assert_eq!(row.facet_ids(), vec!["advantage".to_string()]);
    assert_eq!(row.actor_id, Some(actor_id));
    assert_eq!(row.roll_kind.as_deref(), Some("check"));
    assert_eq!(row.check_id.as_deref(), Some("stealth"));
    assert_eq!(row.reroll_of, None);
}

#[tokio::test]
async fn a_5e_check_rolled_normally_is_the_declared_formula() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");
    roll_with(
        &state,
        owner_id,
        world_id,
        actor_id,
        "stealth",
        Advantage::Normal,
    )
    .await
    .expect("a plain check rolls");
    let row = only_roll(&state, world_id);
    assert_eq!(row.formula, "1d20 + MODIFIER");
    assert!(row.facet_ids().is_empty());
    assert_eq!(row.roll_kind.as_deref(), Some("check"));
}

#[test]
fn the_schema_defaults_a_check_to_a_normal_roll() {
    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish();
    let sdl = schema.sdl();
    let declaration = sdl
        .lines()
        .find(|line| line.trim_start().starts_with("rollCheck("))
        .expect("rollCheck must be declared");
    assert!(
        declaration.contains("advantage: Advantage = NORMAL"),
        "{declaration}"
    );
}

/// SC-005: a system without facets refuses the choice and rolls its own
/// formula untouched. Roll for Shoes declares no checks, so the untouched
/// half is shown on Cypher, which declares one and registers no facets.
#[tokio::test]
async fn a_system_without_facets_refuses_advantage_and_rolls_its_formula_untouched() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "roll_for_shoes");
    let err = roll_with(
        &state,
        owner_id,
        world_id,
        actor_id,
        "anything",
        Advantage::Advantage,
    )
    .await
    .expect_err("Roll for Shoes has no advantage");
    assert_eq!(err.message, "This system does not roll with advantage.");
    assert_eq!(roll_count(&state, world_id), 0);

    let (owner_id, world_id, actor_id) = world_with_actor(&state, "cypher_system");
    roll_with(
        &state,
        owner_id,
        world_id,
        actor_id,
        "task",
        Advantage::Disadvantage,
    )
    .await
    .expect_err("Cypher has no disadvantage either");
    roll_with(
        &state,
        owner_id,
        world_id,
        actor_id,
        "task",
        Advantage::Normal,
    )
    .await
    .expect("a plain Cypher task rolls");
    let row = only_roll(&state, world_id);
    assert_eq!(row.formula, "1d20");
    assert!(row.facet_ids().is_empty());
}

/// FR-018: a sheet draws the advantage picker only where the system has
/// somewhere for the choice to go, and the query that says so sits beside
/// the checks it would apply to.
#[test]
fn only_a_system_with_facets_rolls_with_advantage() {
    use super::rolls_with_advantage;
    assert!(rolls_with_advantage(Some("dnd5e")));
    assert!(!rolls_with_advantage(Some("roll_for_shoes")));
    assert!(!rolls_with_advantage(Some("cypher_system")));
    assert!(!rolls_with_advantage(None));

    let sdl = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish()
    .sdl();
    assert!(sdl.contains("rollsWithAdvantage(worldId: UUID!): Boolean!"));
}

// ---------------------------------------------------------------------------
// Spec 084 US2: Halfling Luck rerolls a natural 1 on the server.
// ---------------------------------------------------------------------------

/// The first `StepRng` seed whose first d20 lands on a 1, found by rolling,
/// so the test never guesses at how the dice crate draws.
fn seed_rolling_a_one() -> u64 {
    let d20 = thunderforge_dice::DiceFormula::parse("1d20").unwrap();
    (0..10_000)
        .find(|seed| {
            let rolled =
                thunderforge_dice::resolve(&d20, &Default::default(), &mut StepRng(*seed)).unwrap();
            rolled.dice[0].rolls[0] == 1
        })
        .expect("some seed rolls a 1")
}

fn set_traits(_state: &AppState, actor_id: Uuid, traits: serde_json::Value) {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actor_system_data SET trait_data = $2 WHERE actor_id = $1",
                actor_id,
                traits,
            )
            .execute(c)
            .await
            .unwrap();
        })
    });
}

async fn roll_seeded(
    state: &AppState,
    owner_id: Uuid,
    world_id: Uuid,
    actor_id: Uuid,
) -> GraphQLRollResolution {
    roll_check_impl(
        state,
        owner_id,
        false,
        world_id,
        actor_id,
        "stealth".to_string(),
        Advantage::Normal,
        &mut StepRng(seed_rolling_a_one()),
    )
    .await
    .expect("the check rolls")
}

#[tokio::test]
async fn a_halflings_natural_one_is_rerolled_and_the_new_roll_counts() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");
    set_traits(
        &state,
        actor_id,
        serde_json::json!({ "level": 5, "facets": ["halfling_luck"] }),
    );

    let resolution = roll_seeded(&state, owner_id, world_id, actor_id).await;
    assert_eq!(resolution.dice.len(), 1);
    let die = &resolution.dice[0];
    assert_eq!(
        die.rolls.len(),
        2,
        "the 1 was rolled again: {:?}",
        die.rolls
    );
    assert_eq!(die.rolls[0], 1);
    assert_eq!(
        die.final_value, die.rolls[1],
        "the new roll is the one used"
    );
    // Dexterity 16 is +3, and proficiency at level 5 is +3.
    assert_eq!(resolution.result_value, f64::from(die.rolls[1] + 6));

    let row = only_roll(&state, world_id);
    assert_eq!(row.formula, "1d20r1 + MODIFIER");
    assert_eq!(row.facet_ids(), vec!["halfling_luck".to_string()]);
}

#[tokio::test]
async fn a_character_without_halfling_luck_keeps_its_one() {
    let state = state_with_real_packs();
    let (owner_id, world_id, actor_id) = world_with_actor(&state, "dnd5e");

    let resolution = roll_seeded(&state, owner_id, world_id, actor_id).await;
    assert_eq!(resolution.dice[0].rolls, vec![1]);
    assert_eq!(resolution.dice[0].final_value, 1);
    assert_eq!(resolution.result_value, 7.0);

    let row = only_roll(&state, world_id);
    assert_eq!(row.formula, "1d20 + MODIFIER");
    assert!(row.facet_ids().is_empty());
}
