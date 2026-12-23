//! Spec 126 T075 (US3): one damage roll of several typed parts, split back
//! into what each part rolled, so each can be adjusted on its own.

use thunderforge_dice::{
    DieOutcome, DieSides, PlaceholderBindings, ResolutionKind, RollResolution,
};

use super::*;

fn die(sides: u32, value: i64) -> DieOutcome {
    DieOutcome {
        sides: DieSides::Numeric(sides),
        rolls: vec![value],
        steps: Vec::new(),
        kept: true,
        final_value: value,
        label: None,
    }
}

fn rolled(formula: &str, dice: Vec<DieOutcome>, total: f64) -> RollResolution {
    RollResolution {
        formula: formula.to_string(),
        dice,
        kind: ResolutionKind::Total(total),
    }
}

#[test]
fn each_part_gets_its_own_dice_and_constants() {
    let parts = vec!["2d6".to_string(), "1d4+1".to_string()];
    let resolution = rolled("(2d6)+(1d4+1)", vec![die(6, 3), die(6, 5), die(4, 2)], 11.0);
    assert_eq!(
        split_damage(&parts, &resolution, &PlaceholderBindings::default()),
        Some(vec![8.0, 3.0])
    );
}

#[test]
fn what_shaping_added_beyond_the_parts_goes_to_the_first() {
    // The system added +3 to the roll (an ability modifier).
    let parts = vec!["1d8".to_string(), "1d6".to_string()];
    let resolution = rolled("(1d8)+(1d6)+3", vec![die(8, 4), die(6, 6)], 13.0);
    assert_eq!(
        split_damage(&parts, &resolution, &PlaceholderBindings::default()),
        Some(vec![7.0, 6.0])
    );
}

#[test]
fn one_part_is_the_whole_roll() {
    let parts = vec!["1d8+2".to_string()];
    let resolution = rolled("1d8+2", vec![die(8, 5)], 7.0);
    assert_eq!(
        split_damage(&parts, &resolution, &PlaceholderBindings::default()),
        Some(vec![7.0])
    );
}

#[test]
fn a_roll_that_does_not_match_its_parts_is_not_split() {
    let parts = vec!["2d6".to_string(), "1d4".to_string()];
    let resolution = rolled("(2d6)+(1d4)", vec![die(6, 3)], 3.0);
    assert_eq!(
        split_damage(&parts, &resolution, &PlaceholderBindings::default()),
        None
    );
}
