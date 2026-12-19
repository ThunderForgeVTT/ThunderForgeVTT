//! Small text rules the reader applies to what the sheet prints (spec 119).

/// "Plug  of Speaking" as "Plug of Speaking": runs of whitespace become one
/// space, and the ends are trimmed.
pub fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `text` ends the way a finished sentence does. D&D Beyond's PDF
/// cuts long boxes off mid-sentence, and a box that does not end like this
/// may have been cut (FR-040). Empty text ends nothing, so it is not cut.
pub fn ends_a_sentence(text: &str) -> bool {
    match text.trim_end().chars().last() {
        None => true,
        Some(last) => matches!(
            last,
            '.' | '!' | '?' | '\u{2026}' | '"' | '\u{201D}' | '\'' | '\u{2019}' | ')' | ']'
        ),
    }
}

/// The reason a box that may have been cut off is shown as uncertain.
pub const MAY_BE_CUT: &str =
    "D&D Beyond's PDF may have cut this off; check it against the character on D&D Beyond.";

/// Whether D&D Beyond's PDF may have cut `text` off: it ends without a
/// sentence-ending mark, on a word in lower case ("even in the"). A box
/// that ends on a capitalised word ("The Ford Wardens") is a name or a
/// list, so it is taken as whole (FR-040).
pub fn looks_cut(text: &str) -> bool {
    !ends_a_sentence(text)
        && text
            .split_whitespace()
            .last()
            .and_then(|word| word.chars().find(|c| c.is_alphabetic()))
            .is_some_and(char::is_lowercase)
}

/// "8: Ability Score Improvement" as "Ability Score Improvement": the level
/// D&D Beyond prints before a feature it repeats (FR-004).
pub fn strip_level_prefix(name: &str) -> &str {
    match name.split_once(':') {
        Some((level, rest))
            if !level.trim().is_empty() && level.trim().chars().all(|c| c.is_ascii_digit()) =>
        {
            rest.trim()
        }
        _ => name,
    }
}

/// A ritual's casting time as the spell prints it, without the ritual's ten
/// minutes (spec 119, T087). D&D Beyond folds them into some rituals' cells
/// and not others: "11m" (1 minute + 10), "1A + 10m", "1h + 10m", beside a
/// plain "1A" or "1m" for other rituals on the same sheet. The ritual itself
/// is carried by `ritual: true`. A minute count of ten or less is left as
/// printed, since no ritual casts in under a minute plus ten.
pub fn ritual_casting_time(code: &str) -> String {
    let code = code.trim();
    if let Some((head, tail)) = code.rsplit_once('+')
        && tail.trim() == "10m"
        && !head.trim().is_empty()
    {
        return head.trim().to_string();
    }
    if let Some(minutes) = code.strip_suffix('m').and_then(|n| n.parse::<u32>().ok())
        && minutes > 10
    {
        return format!("{}m", minutes - 10);
    }
    code.to_string()
}

/// D&D Beyond's casting time codes in words: "1A" is "1 action",
/// "1h + 10m" is "1 hour + 10 minutes". Text in no known shape is kept as
/// printed.
pub fn casting_time_words(code: &str) -> String {
    let code = code.trim();
    let parts: Option<Vec<String>> = code
        .split('+')
        .map(|part| unit_words(part.trim()))
        .collect();
    match parts {
        Some(parts) if !parts.is_empty() => parts.join(" + "),
        _ => code.to_string(),
    }
}

fn unit_words(part: &str) -> Option<String> {
    let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
    let count: u32 = digits.parse().ok()?;
    let unit = part[digits.len()..].trim();
    let (one, many) = match unit {
        "A" => ("action", "actions"),
        "BA" => ("bonus action", "bonus actions"),
        "R" => ("reaction", "reactions"),
        "m" => ("minute", "minutes"),
        "h" => ("hour", "hours"),
        "d" => ("day", "days"),
        _ => return None,
    };
    Some(format!("{count} {}", if count == 1 { one } else { many }))
}

/// A spell's save/hit cell, split: "CON 17 / +9", "WIS 12", "+4", "--".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveHit {
    /// The neutral ability key: "con".
    pub save_ability: Option<String>,
    pub save_dc: Option<i32>,
    pub attack_bonus: Option<i32>,
}

const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

pub fn split_save_hit(cell: &str) -> SaveHit {
    let mut out = SaveHit::default();
    for part in cell.split('/').map(str::trim) {
        if let Some((ability, dc)) = part.split_once(' ')
            && ABILITIES.contains(&ability.trim().to_uppercase().as_str())
            && let Ok(dc) = dc.trim().parse::<i32>()
        {
            out.save_ability = Some(ability.trim().to_lowercase());
            out.save_dc = Some(dc);
        } else if part.starts_with(['+', '-'])
            && let Ok(bonus) = part.trim_start_matches('+').parse::<i32>()
        {
            out.attack_bonus = Some(bonus);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_collapse() {
        assert_eq!(collapse_spaces("Plug  of Speaking"), "Plug of Speaking");
        assert_eq!(collapse_spaces("  Dagger \t"), "Dagger");
        assert_eq!(collapse_spaces(""), "");
    }

    #[test]
    fn sentence_endings() {
        for ended in [
            "He hums.",
            "Run!",
            "Why?",
            "And then\u{2026}",
            "\u{201C}Never.\u{201D}",
            "She said \"no\"",
            "(see above)",
            "[R]",
            "it's the 'end'",
            "the \u{2018}end\u{2019}",
            "",
            "Done.  ",
        ] {
            assert!(ends_a_sentence(ended), "{ended:?}");
        }
        for cut in ["even in the", "rolls,", "a list:"] {
            assert!(!ends_a_sentence(cut), "{cut:?}");
        }
    }

    #[test]
    fn cut_text() {
        assert!(looks_cut("Quiet, patient, and even in the"));
        assert!(looks_cut("which adds to your initiative"));
        assert!(!looks_cut("The Ford Wardens"));
        assert!(!looks_cut("Hums while she bandages."));
        assert!(!looks_cut(""));
        assert!(!looks_cut("PHB 29"));
    }

    #[test]
    fn level_prefixes() {
        assert_eq!(
            strip_level_prefix("8: Ability Score Improvement"),
            "Ability Score Improvement"
        );
        assert_eq!(strip_level_prefix("12:Feat"), "Feat");
        assert_eq!(strip_level_prefix("Arcane Recovery"), "Arcane Recovery");
        assert_eq!(
            strip_level_prefix("Reactive Spell: 1 Reaction"),
            "Reactive Spell: 1 Reaction"
        );
    }

    /// T087: a ritual's folded ten minutes come off; what is left is the
    /// spell's own casting time.
    #[test]
    fn ritual_casting_times_drop_the_ritual_s_ten_minutes() {
        for (code, plain) in [
            ("11m", "1m"),
            ("20m", "10m"),
            ("1A + 10m", "1A"),
            ("1h + 10m", "1h"),
            ("1h  +  10m", "1h"),
            ("1A", "1A"),
            ("1m", "1m"),
            ("10m", "10m"),
            ("1h", "1h"),
            ("+ 10m", "+ 10m"),
            ("Special", "Special"),
            ("", ""),
        ] {
            assert_eq!(ritual_casting_time(code), plain, "{code:?}");
        }
    }

    #[test]
    fn casting_times_in_words() {
        for (code, words) in [
            ("1A", "1 action"),
            ("1BA", "1 bonus action"),
            ("1R", "1 reaction"),
            ("1m", "1 minute"),
            ("11m", "11 minutes"),
            ("1h", "1 hour"),
            ("8h", "8 hours"),
            ("1A + 10m", "1 action + 10 minutes"),
            ("1h + 10m", "1 hour + 10 minutes"),
            ("Special", "Special"),
            ("", ""),
        ] {
            assert_eq!(casting_time_words(code), words, "{code:?}");
        }
    }

    #[test]
    fn save_and_hit_split() {
        assert_eq!(
            split_save_hit("CON 17 / +9"),
            SaveHit {
                save_ability: Some("con".into()),
                save_dc: Some(17),
                attack_bonus: Some(9),
            }
        );
        assert_eq!(
            split_save_hit("WIS 12"),
            SaveHit {
                save_ability: Some("wis".into()),
                save_dc: Some(12),
                attack_bonus: None,
            }
        );
        assert_eq!(
            split_save_hit("+4"),
            SaveHit {
                attack_bonus: Some(4),
                ..SaveHit::default()
            }
        );
        assert_eq!(
            split_save_hit("-1"),
            SaveHit {
                attack_bonus: Some(-1),
                ..SaveHit::default()
            }
        );
        assert_eq!(split_save_hit("--"), SaveHit::default());
        assert_eq!(split_save_hit(""), SaveHit::default());
    }
}
