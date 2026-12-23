//! The bounds a caller's formula text meets before anything walks it: its
//! length, how deeply it nests, the size of a die and the number of dice.
//! Plus the explosion arithmetic and the `x` then `cs` spelling.
//!
//! Every refusal here must come back as an error. None may panic or
//! overflow the stack.

use crate::{
    ChainStep, DiceFormula, FormulaError, PlaceholderBindings, Recorded, ReplayEdit,
    ResolutionKind, RollResolution, replay, resolve,
};

/// Cycles through fixed `next_u32` values, so a face is `value % sides + 1`.
struct ScriptedRng {
    values: Vec<u32>,
    pos: usize,
}

impl rand_core::TryRng for ScriptedRng {
    type Error = std::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let v = self.values[self.pos % self.values.len()];
        self.pos += 1;
        Ok(v)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::from(self.try_next_u32()?))
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        for b in dest.iter_mut() {
            *b = self.try_next_u32()? as u8;
        }
        Ok(())
    }
}

fn roll(source: &str, values: Vec<u32>) -> Result<RollResolution, FormulaError> {
    let formula = DiceFormula::parse(source)?;
    let mut rng = ScriptedRng { values, pos: 0 };
    resolve(&formula, &PlaceholderBindings::new(), &mut rng)
}

fn refused(source: &str) -> String {
    match DiceFormula::parse(source) {
        Ok(_) => panic!("{} chars parsed, but should be refused", source.len()),
        Err(e) => e.to_string(),
    }
}

// ---- length -------------------------------------------------------------

#[test]
fn a_formula_of_the_maximum_length_is_read() {
    let source = format!("1d20{}", " ".repeat(1_000 - 4));
    assert_eq!(source.chars().count(), 1_000);
    DiceFormula::parse(&source).expect("1,000 characters is allowed");
}

#[test]
fn a_formula_one_character_too_long_is_refused() {
    let source = format!("1d20{}", " ".repeat(1_000 - 3));
    assert!(refused(&source).contains("longer than 1000 characters"));
}

#[test]
fn a_megabyte_formula_is_refused_without_being_read() {
    let source = "(".repeat(1 << 20);
    assert!(refused(&source).contains("longer than 1000 characters"));
}

// ---- nesting ------------------------------------------------------------

fn nested(open: &str, inner: &str, close: &str, depth: usize) -> String {
    format!("{}{inner}{}", open.repeat(depth), close.repeat(depth))
}

#[test]
fn modest_nesting_is_read() {
    for source in [
        nested("(", "1d6", ")", 20),
        nested("-", "1d6", "", 20),
        nested("floor(", "1d6", ")", 20),
        nested("{", "1d6", "}", 20),
        format!("1d20{}", " + 1".repeat(25)),
    ] {
        DiceFormula::parse(&source).unwrap_or_else(|e| panic!("{source}: {e}"));
    }
}

#[test]
fn deep_parentheses_are_refused() {
    assert!(refused(&nested("(", "1", ")", 100)).contains("nested too deeply"));
}

#[test]
fn deep_unary_minus_is_refused() {
    assert!(refused(&nested("-", "1", "", 100)).contains("nested too deeply"));
}

#[test]
fn deep_functions_are_refused() {
    assert!(refused(&nested("abs(", "1", ")", 80)).contains("nested too deeply"));
}

#[test]
fn deep_pools_are_refused() {
    assert!(refused(&nested("{", "1", "}", 100)).contains("nested too deeply"));
}

#[test]
fn deep_dice_counts_and_sizes_are_refused() {
    assert!(refused(&nested("(", "1", ")d6", 100)).contains("nested too deeply"));
    assert!(refused(&nested("1d(", "6", ")", 100)).contains("nested too deeply"));
}

/// `1+1+1+...` nests to the left one level per operator, and every walk of
/// the tree (evaluation, rewriting, dropping it) recurses that deep.
#[test]
fn a_long_operator_chain_is_refused() {
    let source = format!("1{}", "+1".repeat(300));
    assert!(source.len() <= 1_000);
    assert!(refused(&source).contains("nested too deeply"));
    let source = format!("1{}", "*1".repeat(300));
    assert!(refused(&source).contains("nested too deeply"));
}

/// The input the report crashed the server with: ~5,000 parentheses, about
/// 10 KB, overflowing a 2 MiB stack. Run on a 512 KiB stack (a quarter of
/// that, half a wasm stack) so a regression shows here and never depends on
/// the test runner's own stack size. The deepest formula allowed is parsed
/// and evaluated on it too.
#[test]
fn deep_input_on_a_small_stack_is_refused_not_overflowed() {
    let inputs = [
        (nested("(", "1", ")", 5_000), true),
        (nested("(", "1", ")", 450), true),
        (nested("-", "1", "", 999), true),
        (nested("{", "1", "}", 450), true),
        (format!("1{}", "+1".repeat(499)), true),
        (format!("1{}", "*1".repeat(499)), true),
        // The deepest allowed: 30 groups around a die, whose count is the
        // 32nd level.
        (nested("{", "1d6x", "}", 30), false),
        (nested("floor(", "1d6", ")", 30), false),
    ];
    let expected: Vec<bool> = inputs.iter().map(|(_, refused)| *refused).collect();
    let outcome = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            inputs
                .iter()
                .map(|(source, _)| {
                    let formula = DiceFormula::parse(source);
                    if let Ok(f) = &formula {
                        // Walk it too: evaluation must stay on the stack.
                        let mut rng = ScriptedRng {
                            values: vec![0],
                            pos: 0,
                        };
                        resolve(f, &PlaceholderBindings::new(), &mut rng)
                            .expect("the deepest formula allowed resolves");
                    }
                    formula.is_err()
                })
                .collect::<Vec<_>>()
        })
        .unwrap()
        .join()
        .expect("parsing must not panic");
    assert_eq!(outcome, expected);
}

// ---- dice count and die size --------------------------------------------

#[test]
fn a_dice_count_past_u32_is_refused_not_wrapped() {
    // 4294967297 wrapped to 1 die.
    let err = roll("4294967297d6", vec![0]).unwrap_err();
    assert_eq!(err, FormulaError::DiceCountExceeded);
}

#[test]
fn a_die_size_past_u32_is_refused_not_wrapped() {
    // 4294967296 wrapped to a 0-sided die.
    let err = roll("1d4294967296", vec![0]).unwrap_err();
    assert!(err.to_string().contains("more than 10000 sides"), "{err}");
}

#[test]
fn a_die_size_past_the_maximum_is_refused() {
    roll("1d10000", vec![0]).expect("a d10000 is allowed");
    let err = roll("1d10001", vec![0]).unwrap_err();
    assert!(err.to_string().contains("more than 10000 sides"), "{err}");
}

#[test]
fn a_placeholder_count_past_u32_is_refused() {
    let formula = DiceFormula::parse("(N)d6").unwrap();
    let bindings = PlaceholderBindings::from([("N".to_string(), 1e20)]);
    let mut rng = ScriptedRng {
        values: vec![0],
        pos: 0,
    };
    let err = resolve(&formula, &bindings, &mut rng).unwrap_err();
    assert_eq!(err, FormulaError::DiceCountExceeded);
}

// ---- explosions add -----------------------------------------------------

#[test]
fn an_exploding_die_adds_its_explosion() {
    // 6 explodes into 3: the die is worth 9 (ast.rs: an extra die is added).
    let r = roll("1d6x", vec![5, 2]).unwrap();
    assert_eq!(r.dice[0].rolls, vec![6, 3]);
    assert_eq!(r.dice[0].steps, vec![ChainStep::Explode]);
    assert_eq!(r.dice[0].final_value, 9);
    assert_eq!(r.kind, ResolutionKind::Total(9.0));
}

#[test]
fn a_chain_of_explosions_adds_every_die() {
    let r = roll("1d6x", vec![5, 5, 1]).unwrap();
    assert_eq!(r.dice[0].rolls, vec![6, 6, 2]);
    assert_eq!(r.dice[0].final_value, 14);
}

#[test]
fn an_explode_once_adds_its_one_die() {
    let r = roll("1d6xo", vec![5, 5]).unwrap();
    assert_eq!(r.dice[0].rolls, vec![6, 6]);
    assert_eq!(r.dice[0].final_value, 12);
}

#[test]
fn a_reroll_replaces_and_an_explosion_then_adds() {
    // 1 rerolls to 6 (the 1 is gone), 6 explodes into 3: 6 + 3.
    let r = roll("1d6r1x", vec![0, 5, 2]).unwrap();
    assert_eq!(r.dice[0].rolls, vec![1, 6, 3]);
    assert_eq!(r.dice[0].final_value, 9);
}

#[test]
fn a_clamp_applies_to_the_exploded_total() {
    let r = roll("1d6xmax8", vec![5, 2]).unwrap();
    assert_eq!(r.dice[0].final_value, 8);
}

#[test]
fn explosions_are_still_capped() {
    let err = roll("1d6x>=1", vec![0]).unwrap_err();
    assert_eq!(err, FormulaError::IterationCapExceeded);
}

#[test]
fn natural_value_reads_every_chain_shape() {
    let die = |rolls: &[i64], steps: &[ChainStep], final_value| crate::DieOutcome {
        sides: crate::DieSides::Numeric(6),
        rolls: rolls.to_vec(),
        steps: steps.to_vec(),
        kept: true,
        final_value,
        label: None,
    };
    use ChainStep::{Explode, Reroll};
    assert_eq!(die(&[4], &[], 4).natural_value(), 4);
    // Stored before spec 083: no steps, every extra value a reroll.
    assert_eq!(die(&[1, 5], &[], 5).natural_value(), 5);
    assert_eq!(die(&[6, 3], &[Explode], 9).natural_value(), 9);
    assert_eq!(die(&[1, 6, 3], &[Reroll, Explode], 9).natural_value(), 9);
    // A reroll after explosions (Heroic Inspiration) replaces the whole die.
    assert_eq!(die(&[6, 3, 2], &[Explode, Reroll], 2).natural_value(), 2);
}

#[test]
fn a_replay_keeps_an_exploded_die_worth_its_sum() {
    let recorded = roll("1d6x + 1", vec![5, 2]).unwrap();
    let bindings = PlaceholderBindings::new();
    let mut rng = ScriptedRng {
        values: vec![0],
        pos: 0,
    };
    let again = replay(
        Recorded {
            formula: "1d6x + 1",
            bindings: &bindings,
            resolution: &recorded,
        },
        None,
        ReplayEdit::None,
        &mut rng,
    )
    .unwrap();
    assert_eq!(again.dice[0].final_value, 9);
    assert_eq!(again.kind, ResolutionKind::Total(10.0));
}

// ---- explode then count successes ----------------------------------------

#[test]
fn explode_then_count_successes_parses() {
    let r = roll("1d6xcs>=3", vec![5, 2]).unwrap();
    assert_eq!(r.dice[0].final_value, 9);
    assert_eq!(r.kind, ResolutionKind::SuccessCount(1));
}

#[test]
fn run_together_modifiers_split_into_keywords() {
    for source in ["1d6xocs>=3", "4d6xkh3", "4d6rrxcs", "1d6xod", "1d6XCS>=3"] {
        DiceFormula::parse(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    }
    // A word that is not a run of modifiers is still refused.
    assert!(DiceFormula::parse("1d6xyz").is_err());
    assert!(DiceFormula::parse("1d6xq").is_err());
}

#[test]
fn a_long_run_of_modifier_letters_is_read_quickly() {
    // A greedy split with backtracking would take exponential time here.
    let source = format!("1d6{}q", "r".repeat(900));
    let started = std::time::Instant::now();
    assert!(DiceFormula::parse(&source).is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}
