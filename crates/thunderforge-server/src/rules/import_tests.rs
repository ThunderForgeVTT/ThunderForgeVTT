//! Spec 126 T063 (FR-035): an imported book's entries carry the rules the
//! server reads from their text, by the system's own phrases, and nothing a
//! payload could claim. A kind the system has no phrases for carries none.
//!
//! Quoted text: System Reference Document 5.2.1 by Wizards of the Coast LLC,
//! https://www.dndbeyond.com/srd, CC-BY-4.0
//! (https://creativecommons.org/licenses/by/4.0/legalcode).

use std::collections::BTreeMap;

use async_graphql::Json;
use serde_json::Value;
use uuid::Uuid;

use crate::combat::fixtures::SYSTEMS_DIR;
use crate::content::ReadValue;
use crate::graphql::mutations_compendium::{
    CreateCompendiumFromImportInput, ImportedEntryInput, create_compendium_from_import_impl,
};
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

const FIREBALL: &str = "A bright streak flashes from you to a point you choose within range \
    and then blossoms with a low roar into a fiery explosion. Each creature in a 20-foot-radius \
    Sphere centered on that point makes a Dexterity saving throw, taking 8d6 Fire damage on a \
    failed save or half as much damage on a successful one.";

fn entry(kind: &str, name: &str, fields: &[(&str, &str)], text: &str) -> ImportedEntryInput {
    let values: BTreeMap<String, ReadValue> = fields
        .iter()
        .map(|(k, v)| (k.to_string(), ReadValue::Clear(v.to_string())))
        .collect();
    ImportedEntryInput {
        kind: kind.to_string(),
        name: name.to_string(),
        name_uncertain: false,
        page: 132,
        values: Some(Json(values)),
        text: Some(text.to_string()),
        suspect: false,
        extras: None,
    }
}

fn import(
    entries: Vec<ImportedEntryInput>,
    replaces: Option<Uuid>,
    hash: &str,
) -> CreateCompendiumFromImportInput {
    CreateCompendiumFromImportInput {
        book_title: "SRD".to_string(),
        source_hash: hash.to_string(),
        system_id: "dnd5e".to_string(),
        parser_version: "test".to_string(),
        page_count: 364,
        silent_page_count: 0,
        replaces_compendium_id: replaces,
        entries,
    }
}

fn rules_of(compendium: Uuid, name: &str) -> Option<Value> {
    let name = name.to_string();
    test_db().run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT rules FROM compendium_entries WHERE compendium_id = $1 AND name = $2",
                compendium,
                name
            )
            .fetch_one(c)
            .await
            .expect("the entry")
        })
    })
}

#[tokio::test]
async fn an_imported_spell_carries_the_rules_read_from_its_text() {
    let state = test_app_state();
    let owner = insert_test_user(&mut test_db());
    let hash = format!("{:0>64}", Uuid::now_v7().simple());
    let entries = vec![
        entry(
            "spell",
            "Fireball",
            &[("castingTime", "Action"), ("duration", "Instantaneous")],
            FIREBALL,
        ),
        entry(
            "magicItem",
            "Bag of Holding",
            &[],
            "This bag has an interior space.",
        ),
    ];
    let book = create_compendium_from_import_impl(
        &state,
        SYSTEMS_DIR,
        owner,
        import(entries.clone(), None, &hash),
    )
    .await
    .expect("imported");

    let rules = rules_of(book.id, "Fireball").expect("the spell carries rules");
    assert_eq!(rules["save"]["ability"], "dexterity");
    assert!(
        rules["parts"].as_array().is_some_and(|p| !p.is_empty()),
        "each sentence is a part: {rules}"
    );
    assert_eq!(
        rules_of(book.id, "Bag of Holding"),
        None,
        "no phrases for that kind"
    );

    // A re-read of the same file reads them again.
    create_compendium_from_import_impl(
        &state,
        SYSTEMS_DIR,
        owner,
        import(entries, Some(book.id), &hash),
    )
    .await
    .expect("re-imported");
    let again = rules_of(book.id, "Fireball").expect("still carries rules");
    assert_eq!(again["save"]["ability"], "dexterity");
}
