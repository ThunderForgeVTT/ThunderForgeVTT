//! Spec 126 R12-R14: an entry's rules status on the server, and a world's
//! rules coverage. Statuses are derived from the data each time, never
//! stored; the only stored piece is a Game Master's mark (`marks`).

use std::collections::BTreeMap;

use serde_json::Value;
use thunderforge_rules::block::RulesBlock;
use thunderforge_rules::conditions::conditions_from_manifest;
use thunderforge_rules::status::{Coverage, RulesStatus, coverage, of, of_condition};
use uuid::Uuid;

/// Why a coverage request is refused.
#[derive(Debug)]
pub enum CoverageRefusal {
    NotGm,
    NotFound,
    Failed(String),
}

impl From<sqlx::Error> for CoverageRefusal {
    fn from(e: sqlx::Error) -> Self {
        CoverageRefusal::Failed(e.to_string())
    }
}

pub const NOT_GM: &str = "Only a Game Master sees the rules coverage";

/// A world's system manifest, or `Null` when it has none.
pub(crate) async fn world_manifest_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
) -> Result<Option<Value>, sqlx::Error> {
    let system = sqlx::query_scalar!("SELECT game_system_id FROM worlds WHERE id = $1", world_id)
        .fetch_optional(&mut *conn)
        .await?
        .flatten();
    Ok(system.and_then(|id| crate::world_system_settings::manifest_of_system(systems_dir, &id)))
}

/// The world's marks, keyed `(kind, id)`, with their notes.
pub(crate) async fn marks_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<BTreeMap<(String, String), String>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT entry_kind, entry_id, note FROM world_rules_marks WHERE world_id = $1",
        world_id
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ((r.entry_kind, r.entry_id), r.note.unwrap_or_default()))
        .collect())
}

/// An entry's status from its stored `rules`, whether it has text a reader
/// could have read, and its mark.
pub fn status_of(
    rules: Option<&Value>,
    has_text: bool,
    manifest: &Value,
    mark: Option<&str>,
) -> RulesStatus {
    let block = rules
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value::<RulesBlock>(v.clone()).ok());
    of(block.as_ref(), has_text, manifest, mark)
}

/// One stored entry's status, for the `rulesStatus` fields: `kind` is
/// `ability`, `item` or `compendium_entry`.
pub async fn entry_status_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    kind: &str,
    entry_id: Uuid,
    rules: Option<&Value>,
    has_text: bool,
) -> Result<RulesStatus, sqlx::Error> {
    let manifest = world_manifest_pg(&mut *conn, systems_dir, world_id)
        .await?
        .unwrap_or(Value::Null);
    let mark = sqlx::query_scalar!(
        "SELECT COALESCE(note, '') AS \"note!\" FROM world_rules_marks
         WHERE world_id = $1 AND entry_kind = $2 AND entry_id = $3",
        world_id,
        kind,
        entry_id.to_string()
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(status_of(rules, has_text, &manifest, mark.as_deref()))
}

/// A condition's status in a world.
pub async fn condition_status_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    condition_id: &str,
) -> Result<RulesStatus, sqlx::Error> {
    let manifest = world_manifest_pg(&mut *conn, systems_dir, world_id)
        .await?
        .unwrap_or(Value::Null);
    let mark = sqlx::query_scalar!(
        "SELECT COALESCE(note, '') AS \"note!\" FROM world_rules_marks
         WHERE world_id = $1 AND entry_kind = 'condition' AND entry_id = $2",
        world_id,
        condition_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let declared = conditions_from_manifest(&manifest);
    let effects = declared
        .iter()
        .find(|c| c.id == condition_id)
        .and_then(|c| c.effects.as_ref());
    Ok(of_condition(effects, mark.as_deref()))
}

/// R14: spells are abilities classed `spell`; monster abilities are the
/// other abilities attached to non-player actors; items are world items
/// with effects; conditions are the system's; entries of the world's books
/// count under their own kind. Game Masters only.
pub async fn world_coverage_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    user_id: Uuid,
    is_admin: bool,
) -> Result<Coverage, CoverageRefusal> {
    let started = std::time::Instant::now();
    if !crate::auth::world_membership::actor_in_world_pg(&mut *conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
    {
        return Err(CoverageRefusal::NotGm);
    }
    let manifest = world_manifest_pg(&mut *conn, systems_dir, world_id)
        .await?
        .unwrap_or(Value::Null);
    let marks = marks_pg(&mut *conn, world_id).await?;
    let mark = |kind: &str, id: String| marks.get(&(kind.to_string(), id)).map(String::as_str);
    let mut entries: Vec<(String, RulesStatus)> = Vec::new();

    let abilities = sqlx::query!(
        r#"SELECT a.id, a.classification, a.rules,
                  COALESCE(NULLIF(btrim(a.description), ''), NULL) IS NOT NULL AS "has_text!",
                  EXISTS (SELECT 1 FROM world_actor_abilities aa
                          JOIN world_actors ac ON ac.id = aa.actor_id
                          WHERE aa.ability_id = a.id AND ac.is_npc) AS "on_npc!"
           FROM world_abilities a WHERE a.world_id = $1"#,
        world_id
    )
    .fetch_all(&mut *conn)
    .await?;
    for a in abilities {
        let kind = if a.classification == "spell" {
            "spell"
        } else if a.on_npc {
            "monster_ability"
        } else {
            continue;
        };
        let status = status_of(
            a.rules.as_ref(),
            a.has_text,
            &manifest,
            mark("ability", a.id.to_string()),
        );
        entries.push((kind.to_string(), status));
    }

    let items = sqlx::query!(
        r#"SELECT i.id, i.rules,
                  COALESCE(NULLIF(btrim(i.description), ''), NULL) IS NOT NULL AS "has_text!"
           FROM world_items i
           WHERE i.world_id = $1
             AND EXISTS (SELECT 1 FROM world_item_effects e WHERE e.item_id = i.id)"#,
        world_id
    )
    .fetch_all(&mut *conn)
    .await?;
    for i in items {
        let status = status_of(
            i.rules.as_ref(),
            i.has_text,
            &manifest,
            mark("item", i.id.to_string()),
        );
        entries.push(("item".to_string(), status));
    }

    for c in conditions_from_manifest(&manifest) {
        let status = of_condition(c.effects.as_ref(), mark("condition", c.id.clone()));
        entries.push(("condition".to_string(), status));
    }

    let book_entries = sqlx::query!(
        r#"SELECT e.id, e.kind, e.rules,
                  (COALESCE(btrim(e.prose_text), '') <> '' OR e.field_values <> '{}'::jsonb)
                      AS "has_text!"
           FROM compendium_entries e
           JOIN world_books wb ON wb.compendium_id = e.compendium_id
           WHERE wb.world_id = $1"#,
        world_id
    )
    .fetch_all(&mut *conn)
    .await?;
    for e in book_entries {
        let status = status_of(
            e.rules.as_ref(),
            e.has_text,
            &manifest,
            mark("compendium_entry", e.id.to_string()),
        );
        entries.push((e.kind, status));
    }

    let out = coverage(&entries);
    for k in &out.kinds {
        if k.total == 0 {
            continue;
        }
        let total = f64::from(k.total);
        for (outcome, n) in [("runs", k.runs), ("partly", k.partly), ("ruling", k.ruling)] {
            crate::rules::metrics::coverage_share(&k.kind, outcome, f64::from(n) / total);
        }
    }
    tracing::debug!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        entries = entries.len(),
        "rules coverage"
    );
    Ok(out)
}
