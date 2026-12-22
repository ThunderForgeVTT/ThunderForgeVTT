//! Spec 126 T045: the sheet import's printed saves as rules (R8).

use super::{content, planned};
use serde_json::{json, Value};

/// Spec 126 T045: a spell whose sheet prints a save carries it as rules the
/// world can run (`rules.save`, R8): its ability and fixed DC, the outcome
/// left as a ruling until the spell's text is read for more.
#[test]
fn a_printed_save_becomes_the_spell_s_rules() {
    let cleric = planned("cleric-7.pdf");
    let flame = &content(&cleric, "spell", "Sacred Flame").fields["attack"];
    let save = &flame["rules"]["save"];
    assert_eq!(save["ability"], json!("dexterity"));
    assert_eq!(save["dc"], json!({ "fixed": 15 }));
    assert_eq!(save["onFail"]["damage"], json!("none"));
    assert!(save["onFail"]["ruling"].is_string(), "{save}");
    assert_eq!(save["onSuccess"]["damage"], json!("none"));

    // A roll to hit is no save: nothing invented.
    let plan = planned("fighter3-wizard2.pdf");
    let bolt = &content(&plan, "spell", "Fire Bolt").fields["attack"];
    assert!(bolt.get("rules").is_none_or(Value::is_null), "{bolt}");
}
