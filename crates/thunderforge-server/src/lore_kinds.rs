//! Spec 108 US3: what kind of thing a lore entry is, and the facts its
//! infobox holds.
//!
//! Five kinds are built in and live here, so they need no rows and can be
//! reworded in code (research R6). A world adds its own kinds as rows of
//! `world_lore_kinds`. An entry names its kind by a built-in key or a
//! custom kind's id, and keeps `{field key: text}` in `field_values`;
//! values outlive the field that asked for them until they are cleared
//! (FR-025).

use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::schema::world_lore_kinds;

/// Longest field value, in characters.
pub const MAX_VALUE_CHARS: usize = 2_000;
/// Most fields one kind may have.
pub const MAX_FIELDS: usize = 24;
/// Longest field label, in characters.
pub const MAX_LABEL_CHARS: usize = 60;

/// One fact a kind asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KindField {
    pub key: String,
    pub label: String,
    /// Shown only to whoever runs the world (FR-023).
    #[serde(default)]
    pub gm_only: bool,
}

/// A kind and its fields, built in or the world's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kind {
    /// A built-in key (`location`) or a custom kind's id.
    pub key: String,
    pub name: String,
    pub built_in: bool,
    pub fields: Vec<KindField>,
}

fn field(key: &str, label: &str) -> KindField {
    KindField {
        key: key.to_owned(),
        label: label.to_owned(),
        gm_only: false,
    }
}

fn gm_field(key: &str, label: &str) -> KindField {
    KindField {
        gm_only: true,
        ..field(key, label)
    }
}

/// The kinds every world has.
pub fn built_ins() -> Vec<Kind> {
    let kind = |key: &str, name: &str, fields: Vec<KindField>| Kind {
        key: key.to_owned(),
        name: name.to_owned(),
        built_in: true,
        fields,
    };
    vec![
        kind(
            "location",
            "Location",
            vec![
                field("region", "Region"),
                field("type", "Type"),
                field("population", "Population"),
                field("ruler", "Ruled by"),
                gm_field("secrets", "Hidden truth"),
            ],
        ),
        kind(
            "person",
            "Person",
            vec![
                field("role", "Role"),
                field("ancestry", "Ancestry"),
                field("home", "Home"),
                field("allegiance", "Allegiance"),
                field("status", "Status"),
                gm_field("motive", "True motive"),
            ],
        ),
        kind(
            "faction",
            "Faction",
            vec![
                field("leader", "Leader"),
                field("seat", "Seat"),
                field("goal", "Known goal"),
                field("allies", "Allies"),
                field("rivals", "Rivals"),
                gm_field("agenda", "Hidden agenda"),
            ],
        ),
        kind(
            "item",
            "Item",
            vec![
                field("type", "Type"),
                field("maker", "Made by"),
                field("holder", "Held by"),
                field("value", "Value"),
                gm_field("curse", "Hidden property"),
            ],
        ),
        kind(
            "event",
            "Event",
            vec![
                field("when", "When"),
                field("where", "Where"),
                field("who", "Who"),
                field("outcome", "Outcome"),
                gm_field("cause", "True cause"),
            ],
        ),
    ]
}

/// The built-in kind with this key.
pub fn built_in(key: &str) -> Option<Kind> {
    built_ins().into_iter().find(|k| k.key == key)
}

/// A custom kind's row as a [`Kind`].
pub fn from_row(id: Uuid, name: String, fields: serde_json::Value) -> Kind {
    Kind {
        key: id.to_string(),
        name,
        built_in: false,
        fields: serde_json::from_value(fields).unwrap_or_default(),
    }
}

/// The kind `key` names in `world_id`: a built-in, or one of the world's
/// own. `None` for a kind since deleted, or another world's.
pub fn kind_in_world(
    conn: &mut PgConnection,
    world_id: Uuid,
    key: &str,
) -> QueryResult<Option<Kind>> {
    if let Some(kind) = built_in(key) {
        return Ok(Some(kind));
    }
    let Ok(id) = Uuid::parse_str(key) else {
        return Ok(None);
    };
    Ok(world_lore_kinds::table
        .find(id)
        .filter(world_lore_kinds::world_id.eq(world_id))
        .select((
            world_lore_kinds::id,
            world_lore_kinds::name,
            world_lore_kinds::fields,
        ))
        .first::<(Uuid, String, serde_json::Value)>(conn)
        .optional()?
        .map(|(id, name, fields)| from_row(id, name, fields)))
}

/// Every kind a world may use: the built-ins, then its own by name.
pub fn kinds_of_world(conn: &mut PgConnection, world_id: Uuid) -> QueryResult<Vec<Kind>> {
    let mut kinds = built_ins();
    kinds.extend(
        world_lore_kinds::table
            .filter(world_lore_kinds::world_id.eq(world_id))
            .order(world_lore_kinds::name.asc())
            .select((
                world_lore_kinds::id,
                world_lore_kinds::name,
                world_lore_kinds::fields,
            ))
            .load::<(Uuid, String, serde_json::Value)>(conn)?
            .into_iter()
            .map(|(id, name, fields)| from_row(id, name, fields)),
    );
    Ok(kinds)
}

/// [`kind_in_world`] through sqlx (spec 109).
pub async fn kind_in_world_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    key: &str,
) -> Result<Option<Kind>, sqlx::Error> {
    if let Some(kind) = built_in(key) {
        return Ok(Some(kind));
    }
    let Ok(id) = Uuid::parse_str(key) else {
        return Ok(None);
    };
    Ok(sqlx::query!(
        "SELECT id, name, fields FROM world_lore_kinds WHERE id = $1 AND world_id = $2",
        id,
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|row| from_row(row.id, row.name, row.fields)))
}

/// [`kinds_of_world`] through sqlx (spec 109).
pub async fn kinds_of_world_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Vec<Kind>, sqlx::Error> {
    let mut kinds = built_ins();
    kinds.extend(
        sqlx::query!(
            "SELECT id, name, fields FROM world_lore_kinds WHERE world_id = $1 ORDER BY name ASC",
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|row| from_row(row.id, row.name, row.fields)),
    );
    Ok(kinds)
}

/// The text of every field value, with whether its field is the Game
/// Master's alone, in the kind's order and then any values the kind no
/// longer asks for (kept, and treated as the Game Master's: nobody chose
/// to show them).
pub fn values_with_sight(
    kind: Option<&Kind>,
    values: &serde_json::Value,
) -> Vec<(String, String, bool)> {
    let Some(map) = values.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(kind) = kind {
        for field in &kind.fields {
            if let Some(text) = map.get(&field.key).and_then(|v| v.as_str()) {
                out.push((field.key.clone(), text.to_owned(), field.gm_only));
            }
        }
    }
    for (key, value) in map {
        let asked = kind.is_some_and(|k| k.fields.iter().any(|f| &f.key == key));
        if let (false, Some(text)) = (asked, value.as_str()) {
            out.push((key.clone(), text.to_owned(), true));
        }
    }
    out
}

/// A field key from a label: lower case, words joined by `_`.
pub fn key_from_label(label: &str) -> String {
    let mut key = String::new();
    for word in label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if !key.is_empty() {
            key.push('_');
        }
        key.push_str(&word.to_lowercase());
    }
    key.chars().take(40).collect()
}

/// Checks and tidies a kind's fields: labels present and short, keys
/// unique (made from labels where missing), at most [`MAX_FIELDS`].
pub fn tidy_fields(fields: Vec<KindField>) -> Result<Vec<KindField>, String> {
    if fields.len() > MAX_FIELDS {
        return Err(format!("a kind holds at most {MAX_FIELDS} fields"));
    }
    let mut out: Vec<KindField> = Vec::new();
    for field in fields {
        let label = field.label.split_whitespace().collect::<Vec<_>>().join(" ");
        if label.is_empty() || label.chars().count() > MAX_LABEL_CHARS {
            return Err(format!(
                "a field's label needs at least one character and at most {MAX_LABEL_CHARS}"
            ));
        }
        let key = if field.key.trim().is_empty() {
            key_from_label(&label)
        } else {
            key_from_label(&field.key)
        };
        if key.is_empty() {
            return Err(format!("\"{label}\" needs a letter or a digit"));
        }
        if out.iter().any(|f| f.key == key) {
            return Err(format!("two fields share the key \"{key}\""));
        }
        out.push(KindField {
            key,
            label,
            gm_only: field.gm_only,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_built_ins_each_with_a_game_master_field() {
        let kinds = built_ins();
        let keys: Vec<&str> = kinds.iter().map(|k| k.key.as_str()).collect();
        assert_eq!(keys, ["location", "person", "faction", "item", "event"]);
        assert!(kinds.iter().all(|k| k.fields.iter().any(|f| f.gm_only)));
    }

    #[test]
    fn removed_fields_keep_their_values_for_the_game_master() {
        let kind = built_in("person").unwrap();
        let values = serde_json::json!({"role": "Brewer", "old": "Gone", "motive": "Revenge"});
        let seen = values_with_sight(Some(&kind), &values);
        assert_eq!(
            seen,
            vec![
                ("role".into(), "Brewer".into(), false),
                ("motive".into(), "Revenge".into(), true),
                ("old".into(), "Gone".into(), true),
            ]
        );
    }

    #[test]
    fn fields_are_tidied_and_keys_kept_unique() {
        let tidy = tidy_fields(vec![
            KindField {
                key: String::new(),
                label: "  Ship's  Captain ".into(),
                gm_only: false,
            },
            KindField {
                key: String::new(),
                label: "Crew".into(),
                gm_only: true,
            },
        ])
        .unwrap();
        assert_eq!(tidy[0].key, "ship_s_captain");
        assert_eq!(tidy[0].label, "Ship's Captain");
        let clash = tidy_fields(vec![
            KindField {
                key: String::new(),
                label: "Crew".into(),
                gm_only: false,
            },
            KindField {
                key: "crew".into(),
                label: "Crew size".into(),
                gm_only: false,
            },
        ]);
        assert!(clash.is_err());
    }
}
