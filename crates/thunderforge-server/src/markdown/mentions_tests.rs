//! Mentions, linking on save, and wiki path links (specs 108 and 113).

use uuid::Uuid;

use super::mentions::*;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn mentions_are_whole_words_outside_links_and_code() {
    let text = "Hesk pours. Heskett does not. [[Hesk]] is linked. `Hesk` is code.\n\n```\nHesk\n```\nMother Hesk laughs; hesk!";
    let found = unlinked_mentions(text, &names(&["Hesk", "Mother Hesk"]));
    let words: Vec<&str> = found.iter().map(|(s, e)| &text[*s..*e]).collect();
    assert_eq!(words, vec!["Hesk", "Mother Hesk", "hesk"]);
}

#[test]
fn a_mention_becomes_a_link_with_the_authors_words() {
    let text = "Ask hesk. Then ask Hesk again.";
    let linked = link_mention(text, &names(&["Hesk"]), 1).expect("second mention");
    assert_eq!(linked, "Ask hesk. Then ask [[Hesk]] again.");
    assert!(link_mention(text, &names(&["Hesk"]), 2).is_none());
    assert_eq!(
        sentence_around(text, unlinked_mentions(text, &names(&["Hesk"]))[1]),
        "Then ask Hesk again."
    );
}

#[test]
fn only_the_first_mention_of_each_target_is_found() {
    let hesk = Uuid::now_v7();
    let order = Uuid::now_v7();
    let text = "Mother Hesk met the Humming Order. Hesk left; the Order stayed. `Hesk`";
    let found = first_mentions(
        text,
        &[
            (hesk, names(&["Mother Hesk", "Hesk"])),
            (order, names(&["Humming Order", "Order"])),
        ],
    );
    let words: Vec<(Uuid, &str)> = found
        .iter()
        .map(|(id, (s, e))| (*id, &text[*s..*e]))
        .collect();
    assert_eq!(words, vec![(hesk, "Mother Hesk"), (order, "Humming Order")]);
    assert_eq!(
        link_ranges(text, &found.iter().map(|(_, r)| *r).collect::<Vec<_>>()),
        "[[Mother Hesk]] met the [[Humming Order]]. Hesk left; the Order stayed. `Hesk`"
    );
}

#[test]
fn short_and_shared_names_never_link() {
    let a = Uuid::now_v7();
    let b = Uuid::now_v7();
    let text = "Ox and the Twins and the Twins again.";
    let found = first_mentions(
        text,
        &[(a, names(&["Ox", "Twins"])), (b, names(&["twins"]))],
    );
    assert!(found.is_empty(), "{found:?}");
    assert!(first_mentions("Heskett", &[(a, names(&["Hesk"]))]).is_empty());
}

#[test]
fn a_link_already_written_is_not_a_mention_and_unlinks_to_its_words() {
    let text = "See [[Hesk|old Hesk]] and [[Order]].";
    assert_eq!(linked_titles(text), vec!["Hesk", "Order"]);
    assert_eq!(
        unlink_first(text, &names(&["hesk"])).unwrap(),
        "See old Hesk and [[Order]]."
    );
    assert_eq!(
        unlink_first(text, &names(&["Order"])).unwrap(),
        "See [[Hesk|old Hesk]] and Order."
    );
    assert!(unlink_first(text, &names(&["Cauldron"])).is_none());
}

#[test]
fn wiki_paths_are_normalised() {
    assert_eq!(
        normalise_wiki_path("/en/factions/humming-order").as_deref(),
        Some("factions/humming-order")
    );
    assert_eq!(
        normalise_wiki_path("/factions/Humming-Order#history").as_deref(),
        Some("factions/humming-order")
    );
    assert_eq!(
        normalise_wiki_path("factions/humming-order.md").as_deref(),
        Some("factions/humming-order")
    );
    assert_eq!(normalise_wiki_path("/pt-br/a/b/").as_deref(), Some("a/b"));
    assert_eq!(normalise_wiki_path("/en").as_deref(), Some("en"));
    assert!(normalise_wiki_path("https://example.com/a").is_none());
    assert!(normalise_wiki_path("mailto:a@b.c").is_none());
    assert!(normalise_wiki_path("#local").is_none());
    assert!(normalise_wiki_path("/uploads/map.png").is_none());
    assert_eq!(title_from_path("factions/humming-order"), "Humming Order");
}

#[test]
fn wiki_links_become_lore_links_and_unknown_ones_are_wanted() {
    let text = "The [Order](/en/factions/humming-order) rules. See [the vault](/places/sealed_vault#door), ![map](/uploads/m.png), [site](https://x.y) and `[x](/a/b)`.";
    let out = rewrite_wiki_links(text, |path| {
        (path == "factions/humming-order").then(|| "Humming Order".to_string())
    });
    assert_eq!(
        out.text,
        "The [[Humming Order|Order]] rules. See [[Sealed Vault|the vault]], ![map](/uploads/m.png), [site](https://x.y) and `[x](/a/b)`."
    );
    assert_eq!(out.resolved, 1);
    assert_eq!(out.unresolved, vec!["places/sealed_vault".to_string()]);
    let same = rewrite_wiki_links("[Humming Order](/factions/humming-order)", |_| {
        Some("Humming Order".to_string())
    });
    assert_eq!(same.text, "[[Humming Order]]");
}
