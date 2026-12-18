//! Spec 117 T015, T029, T034: replacements, diffs and sections on strings.

use super::*;

fn reps(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

// --- US3: replacements ------------------------------------------------------

#[test]
fn replacements_apply_in_order_each_to_what_the_last_left() {
    let text = "The quarter has three bridges.\n\n## Trade\nWool.\n";
    let out = apply_replacements(
        text,
        &reps(&[
            ("three bridges", "four bridges"),
            ("## Trade\n", "## Trade\nSalt and wool.\n"),
            // Matches only text the first replacement put there.
            ("four bridges.", "four bridges, one of them new."),
        ]),
    )
    .unwrap();
    assert_eq!(
        out,
        "The quarter has four bridges, one of them new.\n\n## Trade\nSalt and wool.\nWool.\n"
    );
}

#[test]
fn a_replacement_must_quote_text_that_is_there_once() {
    let text = "a cat and a cat and a dog";
    assert_eq!(
        apply_replacements(text, &reps(&[("dog", "fox"), ("a cat", "x")])),
        Err(ReplaceError::Ambiguous(2, 2))
    );
    assert_eq!(
        apply_replacements(text, &reps(&[("bird", "x")])),
        Err(ReplaceError::NotFound(1))
    );
    assert_eq!(
        apply_replacements(text, &reps(&[("dog", "x"), ("", "y")])),
        Err(ReplaceError::Empty(2))
    );
    assert_eq!(apply_replacements(text, &[]), Err(ReplaceError::Nothing));
}

#[test]
fn a_replacement_that_changes_nothing_leaves_the_text_as_it_was() {
    let text = "Same as ever.";
    assert_eq!(
        apply_replacements(text, &reps(&[("ever", "ever")])).unwrap(),
        text
    );
}

#[test]
fn each_refusal_says_what_to_do() {
    assert_eq!(ReplaceError::Ambiguous(3, 2).code(), "LORE_EDIT_AMBIGUOUS");
    assert!(
        ReplaceError::Ambiguous(3, 2)
            .message()
            .contains("Replacement 3")
    );
    assert!(
        ReplaceError::NotFound(1)
            .message()
            .contains("Read the entry again")
    );
    assert_eq!(ReplaceError::Empty(1).code(), "LORE_EDIT_EMPTY");
}

// --- US7, US8: diffs and links ----------------------------------------------

#[test]
fn a_diff_is_unified_with_three_lines_of_context() {
    let old = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";
    let new = "one\ntwo\nthree\nfour\nFIVE\nsix\nseven\neight\n";
    let diff = unified_diff(old, new, "revision a", "current");
    assert!(diff.starts_with("--- revision a\n+++ current\n"), "{diff}");
    assert!(diff.contains("@@ -2,7 +2,7 @@"), "{diff}");
    assert!(diff.contains("\n-five\n+FIVE\n"), "{diff}");
    assert!(!diff.contains("one"), "{diff}");
}

#[test]
fn the_same_text_has_no_diff() {
    assert_eq!(unified_diff("a\n", "a\n", "x", "y"), "");
}

#[test]
fn the_links_a_change_adds_are_the_new_ones() {
    let old = "Ruled by [[The Humming Order]].";
    let new = "Ruled by [[the humming order|the Order]], foe of [[Mother Hesk]] and [[Nowhere]].";
    assert_eq!(added_links(old, new), vec!["Mother Hesk", "Nowhere"]);
    assert!(added_links(new, new).is_empty());
}

// --- US9: sections ----------------------------------------------------------

const HUB: &str = "\
# The City

Opening words.

## Districts

The districts are many.

### Tower Quarter

Bridges.

```
## not a heading
```

## Trade

Wool.

## Districts

Again, by mistake.
";

#[test]
fn a_section_runs_to_the_next_heading_of_its_level_or_higher() {
    let found = section(HUB, &Wanted::Anchor("h-districts".into()))
        .unwrap()
        .unwrap();
    assert_eq!(found.heading.text, "Districts");
    assert_eq!(found.heading.level, 2);
    assert_eq!(
        found.markdown,
        "## Districts\n\nThe districts are many.\n\n### Tower Quarter\n\nBridges.\n\n```\n## not a heading\n```\n\n"
    );
}

#[test]
fn a_section_found_by_text_ignores_case() {
    let found = section(HUB, &Wanted::Text("tower quarter".into()))
        .unwrap()
        .unwrap();
    assert_eq!(found.heading.anchor, "h-tower-quarter");
    assert_eq!(
        found.markdown,
        "### Tower Quarter\n\nBridges.\n\n```\n## not a heading\n```\n\n"
    );
}

#[test]
fn the_last_section_runs_to_the_end() {
    let found = section(HUB, &Wanted::Anchor("districts-1".into()))
        .unwrap()
        .unwrap();
    assert_eq!(found.markdown, "## Districts\n\nAgain, by mistake.\n");
}

#[test]
fn two_headings_alike_are_asked_for_by_anchor() {
    assert_eq!(
        section(HUB, &Wanted::Text("Districts".into())),
        Err(vec!["h-districts".to_owned(), "h-districts-1".to_owned()])
    );
}

#[test]
fn a_missing_heading_is_none_and_code_is_never_a_heading() {
    assert_eq!(
        section(HUB, &Wanted::Text("not a heading".into())),
        Ok(None)
    );
    let all: Vec<String> = headings(HUB).into_iter().map(|h| h.anchor).collect();
    assert_eq!(
        all,
        vec![
            "h-the-city",
            "h-districts",
            "h-tower-quarter",
            "h-trade",
            "h-districts-1"
        ]
    );
}

#[test]
fn anchors_match_the_rendered_page() {
    let html = crate::markdown::render_to_safe_html(HUB);
    for h in headings(HUB) {
        assert!(
            html.contains(&format!("id=\"{}\"", h.anchor)),
            "{} in {html}",
            h.anchor
        );
    }
}
