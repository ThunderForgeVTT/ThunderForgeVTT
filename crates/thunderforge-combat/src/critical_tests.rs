//! Spec 126 T019 (O1): what crits, why, and how critical damage is rolled.

use thunderforge_dice::PlaceholderBindings;

use super::*;
use crate::attack::roll;
use crate::dice::ScriptedDice;
use crate::records::{OUTCOME_CRITICAL, OUTCOME_HIT, OUTCOME_MISS};

fn natural_twenty() -> CriticalRange {
    CriticalRange {
        natural: vec![20],
        widening: None,
    }
}

fn face_of(formula: &str, faces: &[u32]) -> (Option<i64>, f64) {
    let mut dice = ScriptedDice::faces(faces.iter().copied());
    let (resolution, total) = roll(formula, &PlaceholderBindings::new(), &mut dice).expect("rolls");
    (natural_face(&resolution), total)
}

#[test]
fn the_natural_face_is_the_kept_die() {
    assert_eq!(face_of("1d20+5", &[17]).0, Some(17));
    // Advantage: the higher die is kept.
    assert_eq!(face_of("2d20kh1+5", &[4, 19]).0, Some(19));
    assert_eq!(face_of("2d20kl1+5", &[4, 19]).0, Some(4));
    assert_eq!(face_of("5", &[]).0, None);
}

#[test]
fn a_declared_natural_face_crits_and_hits_whatever_the_defence() {
    let range = natural_twenty();
    let (outcome, reasons) = judge_critical(true, Some(30), 25.0, Some(20), Some(&range), None);
    assert_eq!(outcome, OUTCOME_CRITICAL);
    assert_eq!(reasons, vec!["critical:natural:20".to_string()]);
    let (outcome, reasons) = judge_critical(true, Some(10), 24.0, Some(19), Some(&range), None);
    assert_eq!(outcome, OUTCOME_HIT);
    assert!(reasons.is_empty());
}

#[test]
fn a_system_without_criticals_never_crits() {
    let (outcome, reasons) = judge_critical(true, Some(10), 25.0, Some(20), None, Some("frozen"));
    assert_eq!(outcome, OUTCOME_HIT);
    assert!(reasons.is_empty());
}

#[test]
fn a_widened_range_crits_on_a_hit_inside_it() {
    let range = CriticalRange {
        natural: vec![20],
        widening: Some(Widening {
            from: 19,
            source: WideningSource::Actor,
        }),
    };
    let (outcome, reasons) = judge_critical(true, Some(15), 24.0, Some(19), Some(&range), None);
    assert_eq!(outcome, OUTCOME_CRITICAL);
    assert_eq!(reasons, vec!["critical:range:19:actor".to_string()]);
    // Twenty is still natural.
    let (outcome, reasons) = judge_critical(true, Some(15), 25.0, Some(20), Some(&range), None);
    assert_eq!(outcome, OUTCOME_CRITICAL);
    assert_eq!(reasons, vec!["critical:natural:20".to_string()]);
    // Eighteen is outside it.
    let (outcome, _) = judge_critical(true, Some(15), 23.0, Some(18), Some(&range), None);
    assert_eq!(outcome, OUTCOME_HIT);
    // A nineteen that misses is a miss.
    let (outcome, _) = judge_critical(true, Some(30), 24.0, Some(19), Some(&range), None);
    assert_eq!(outcome, OUTCOME_MISS);
    // The same nineteen by a creature without the widening is an ordinary hit.
    let (outcome, _) = judge_critical(
        true,
        Some(15),
        24.0,
        Some(19),
        Some(&natural_twenty()),
        None,
    );
    assert_eq!(outcome, OUTCOME_HIT);
}

#[test]
fn the_widest_widening_wins_and_never_narrows() {
    let actor = Widening {
        from: 19,
        source: WideningSource::Actor,
    };
    let ability = Widening {
        from: 20,
        source: WideningSource::Ability,
    };
    assert_eq!(widest(&[Some(actor), Some(ability)]), Some(actor));
    let keen = Widening {
        from: 18,
        source: WideningSource::Ability,
    };
    assert_eq!(widest(&[Some(actor), Some(keen)]), Some(keen));
    assert_eq!(widest(&[None, None]), None);
}

#[test]
fn a_condition_makes_a_hit_critical_but_not_a_miss() {
    let range = natural_twenty();
    let (outcome, reasons) =
        judge_critical(true, Some(10), 14.0, Some(9), Some(&range), Some("frozen"));
    assert_eq!(outcome, OUTCOME_CRITICAL);
    assert_eq!(reasons, vec!["condition:frozen:crit_on_hit".to_string()]);
    let (outcome, _) = judge_critical(true, Some(20), 14.0, Some(9), Some(&range), Some("frozen"));
    assert_eq!(outcome, OUTCOME_MISS);
}

#[test]
fn rolling_the_dice_twice_doubles_dice_not_modifiers() {
    let formula =
        critical_damage_formula("2d6+3", CriticalDamage::RollDiceTwice).expect("rewrites");
    // The dice crate prints a rewritten formula canonically, spaced.
    assert_eq!(formula, "4d6 + 3");
    let both =
        critical_damage_formula("(1d8+2)+(2d6)", CriticalDamage::RollDiceTwice).expect("rewrites");
    let (_, total) = face_of(&both, &[1, 1, 1, 1, 1, 1]);
    assert_eq!(total, 8.0, "six dice of 1, plus 2 once: {both}");
    let mut dice = ScriptedDice::faces([1, 2, 3, 4]);
    let (_, total) = roll(&formula, &PlaceholderBindings::new(), &mut dice).expect("rolls");
    assert_eq!(total, 13.0);
    assert_eq!(critical_total(CriticalDamage::RollDiceTwice, total), 13.0);
}

#[test]
fn doubling_the_total_rolls_once_and_doubles_everything() {
    let formula = critical_damage_formula("2d6+3", CriticalDamage::DoubleTotal).expect("same");
    assert_eq!(formula, "2d6+3");
    let mut dice = ScriptedDice::faces([3, 4]);
    let (_, total) = roll(&formula, &PlaceholderBindings::new(), &mut dice).expect("rolls");
    assert_eq!(total, 10.0);
    assert_eq!(critical_total(CriticalDamage::DoubleTotal, total), 20.0);
}

#[test]
fn the_damage_mode_is_a_facet() {
    assert_eq!(
        critical_damage_facet(CriticalDamage::RollDiceTwice),
        "critical_damage:roll_dice_twice"
    );
    assert_eq!(
        critical_damage_facet(CriticalDamage::DoubleTotal),
        "critical_damage:double_total"
    );
}
