//! Spec 126 T058 (US4, R12-R14): a world's rules coverage counts spells,
//! monster abilities, items and conditions by status, keeps Game Master
//! marks apart, ranks what is missing, and is for Game Masters only; a mark
//! is announced to the table.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::combat::fixtures::pg::*;
use crate::combat::save_tests::{hold_person, spell};
use crate::rules::coverage::{CoverageRefusal, world_coverage_pg};
use crate::rules::marks::{MarkRefusal, clear_mark_pg, set_mark_pg};
use crate::test_support::pg::{TestDb, test_db};
use thunderforge_rules::block::MissingKind;
use thunderforge_rules::status::{Coverage, KindCoverage};

fn coverage(db: &mut TestDb, world_id: Uuid, user: Uuid) -> Result<Coverage, CoverageRefusal> {
    db.run(move |c| {
        Box::pin(async move { world_coverage_pg(c, SYSTEMS_DIR, world_id, user, false).await })
    })
}

fn kind<'a>(c: &'a Coverage, name: &str) -> &'a KindCoverage {
    c.kinds
        .iter()
        .find(|k| k.kind == name)
        .unwrap_or_else(|| panic!("no {name} in {c:?}"))
}

/// An item with one effect and (maybe) rules.
fn item(db: &mut TestDb, t: &FightTable, name: &str, rules: Option<Value>) -> Uuid {
    let (world_id, gm, name) = (t.world_id, t.gm, name.to_owned());
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO world_items (origin, id, world_id, name, created_by, rules)
                 VALUES ('Authored', $1, $2, $3, $4, $5)",
                id,
                world_id,
                name,
                gm,
                rules,
            )
            .execute(&mut *c)
            .await
            .expect("insert item");
            sqlx::query!(
                "INSERT INTO world_item_effects (id, item_id, effect_type, formula, target,
                     sort_order)
                 VALUES ($1, $2, 'damage', '1d6', 'one creature', 0)",
                Uuid::now_v7(),
                id,
            )
            .execute(&mut *c)
            .await
            .expect("insert item effect");
            id
        })
    })
}

fn mark_events(db: &mut TestDb, world_id: Uuid) -> i64 {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT COUNT(*) FROM world_events WHERE world_id = $1 AND event_code = 52",
                world_id
            )
            .fetch_one(c)
            .await
            .expect("count")
            .unwrap_or(0)
        })
    })
}

#[test]
fn coverage_counts_each_kind_and_ranks_what_is_missing() {
    let mut db = test_db();
    let t = table(&mut db);
    // A spell that runs: no text behind it, every piece expressed.
    spell(
        &mut db,
        &t,
        t.aria_actor,
        "Hold Person",
        hold_person(13),
        None,
    );
    // A spell partly: one part the engine cannot run.
    let mut web = hold_person(12);
    web["parts"] = json!([
        { "text": "must succeed on a Wisdom saving throw", "expressedBy": "save" },
        { "text": "The webs are Difficult Terrain", "missingKind": "difficult_terrain" }
    ]);
    spell(&mut db, &t, t.aria_actor, "Web", web, None);
    // A spell with nothing: needs a ruling.
    let wish = spell(&mut db, &t, t.aria_actor, "Wish", Value::Null, None);
    // An item with effects, and the ogre's club (a monster's ability).
    item(&mut db, &t, "Flame Tongue", None);

    let c = coverage(&mut db, t.world_id, t.gm).expect("a GM sees coverage");
    let spells = kind(&c, "spell");
    assert_eq!(
        (spells.total, spells.runs, spells.partly, spells.ruling),
        (3, 1, 1, 1)
    );
    let monster = kind(&c, "monster_ability");
    assert_eq!(monster.total, 1, "the ogre's Greatclub; Aria's are hers");
    assert_eq!(kind(&c, "item").total, 1);
    assert_eq!(kind(&c, "condition").total, 15, "the system's conditions");
    assert_eq!(c.missing[0].missing_kind, MissingKind::DifficultTerrain);
    assert_eq!(c.missing[0].entries, 1);

    // A mark is counted apart, as a ruling, and never raises a status.
    let world_id = t.world_id;
    let gm = t.gm;
    db.run(move |c| {
        Box::pin(async move {
            set_mark_pg(
                c,
                world_id,
                "ability",
                &wish.to_string(),
                Some("Table's call"),
                gm,
                false,
            )
            .await
            .expect("mark");
        })
    });
    let c = coverage(&mut db, t.world_id, t.gm).expect("coverage");
    let spells = kind(&c, "spell");
    assert_eq!((spells.ruling, spells.marked_by_gm), (1, 1));
}

#[test]
fn players_are_refused_coverage() {
    let mut db = test_db();
    let t = table(&mut db);
    assert!(matches!(
        coverage(&mut db, t.world_id, t.player),
        Err(CoverageRefusal::NotGm)
    ));
}

#[test]
fn a_mark_is_announced_and_only_a_gm_may_set_it() {
    let mut db = test_db();
    let t = table(&mut db);
    let (world_id, gm, player) = (t.world_id, t.gm, t.player);
    let refused = db.run(move |c| {
        Box::pin(async move {
            set_mark_pg(c, world_id, "condition", "grappled", None, player, false).await
        })
    });
    assert!(matches!(refused, Err(MarkRefusal::NotGm)));
    let bad = db.run(move |c| {
        Box::pin(async move { set_mark_pg(c, world_id, "spellbook", "x", None, gm, false).await })
    });
    assert!(matches!(bad, Err(MarkRefusal::UnknownKind)));
    assert_eq!(mark_events(&mut db, world_id), 0);

    db.run(move |c| {
        Box::pin(async move {
            set_mark_pg(c, world_id, "condition", "grappled", None, gm, false)
                .await
                .expect("mark");
        })
    });
    assert_eq!(mark_events(&mut db, world_id), 1);
    let c = coverage(&mut db, t.world_id, t.gm).expect("coverage");
    assert_eq!(kind(&c, "condition").marked_by_gm, 1);

    db.run(move |c| {
        Box::pin(async move {
            clear_mark_pg(c, world_id, "condition", "grappled", gm, false)
                .await
                .expect("clear");
        })
    });
    assert_eq!(mark_events(&mut db, world_id), 2);
    let c = coverage(&mut db, t.world_id, t.gm).expect("coverage");
    assert_eq!(kind(&c, "condition").marked_by_gm, 0);
}
