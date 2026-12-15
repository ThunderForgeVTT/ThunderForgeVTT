use super::*;

#[test]
fn documents_and_secrets_split_out_of_the_text() {
    let text =
        "Intro.\n\n:::letter\nDear Hesk,\n:::\n\nMiddle.\n:::secret ab12cd\nThe door.\n:::\nEnd.\n";
    let parts = segments(text);
    assert_eq!(
        parts,
        vec![
            Segment::Plain("Intro.\n\n".into()),
            Segment::Document {
                kind: DocKind::Letter,
                body: "Dear Hesk,\n".into()
            },
            Segment::Plain("\nMiddle.\n".into()),
            Segment::Secret {
                key: "ab12cd".into(),
                body: "The door.\n".into()
            },
            Segment::Plain("End.\n".into()),
        ]
    );
    assert_eq!(join(&parts), text);
}

#[test]
fn a_secret_the_reader_may_not_see_leaves_no_trace() {
    let text = "Open words.\n\n:::secret ab12cd\nBehind the door sleeps a brother.\n:::\n\nMore open words.\n";
    let player = content_for_reader(text, |_| false);
    assert!(!player.contains("brother"), "{player}");
    assert!(!player.contains("secret"), "{player}");
    assert!(!player.contains(":::"), "{player}");
    assert!(player.contains("Open words.") && player.contains("More open words."));
    assert_eq!(content_for_reader(text, |_| true), text);
    assert_eq!(content_for_reader(text, |key| key == "ab12cd"), text);
}

#[test]
fn an_unterminated_secret_runs_to_the_end_but_a_document_does_not() {
    let secret = "Open.\n:::secret\nNever shown.\nStill secret.\n";
    let player = content_for_reader(secret, |_| false);
    assert_eq!(player, "Open.\n");

    let doc = "Open.\n:::notice\nPinned words.\n";
    assert_eq!(segments(doc), vec![Segment::Plain(doc.into())]);
}

#[test]
fn fences_inside_code_stay_code() {
    let text = "```\n:::secret\nnot a secret\n:::\n```\n";
    assert_eq!(segments(text), vec![Segment::Plain(text.into())]);
    assert_eq!(content_for_reader(text, |_| false), text);
}

#[test]
fn blocks_do_not_nest() {
    let text = ":::letter\nDear,\n:::secret\nhidden\n:::\n";
    // The letter closes at the first closer; the inner opener is its text.
    let parts = segments(text);
    assert_eq!(
        parts,
        vec![Segment::Document {
            kind: DocKind::Letter,
            body: "Dear,\n:::secret\nhidden\n".into()
        }]
    );
}

#[test]
fn keys_are_given_once_and_kept() {
    let text = "A\n:::secret\none\n:::\n:::secret keep01\ntwo\n:::\n";
    let saved = assign_secret_keys(text);
    let keys = secret_keys(&saved);
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[1], "keep01");
    assert_eq!(keys[0].len(), 6);
    assert_ne!(keys[0], keys[1]);
    assert_eq!(
        assign_secret_keys(&saved),
        saved,
        "a second save changes nothing"
    );
    assert_eq!(assign_secret_keys("no blocks"), "no blocks");
}

#[test]
fn documents_render_as_asides_and_headings_carry_ids() {
    let html = crate::markdown::render_to_safe_html(
        "# The Cellar\n\n:::notice\n**Credit stopped.**\n:::\n\n:::handout\nA map.\n:::\n",
    );
    assert!(
        html.contains("<aside class=\"lore-doc lore-doc-notice\" data-doc=\"0\">"),
        "{html}"
    );
    assert!(html.contains("<strong>Credit stopped.</strong>"), "{html}");
    assert!(html.contains("data-doc=\"1\""), "{html}");
    assert!(html.contains("id=\"h-the-cellar\""), "{html}");
    assert!(!html.contains("TFBLOCK"), "{html}");
    assert_eq!(
        html.matches("<aside").count(),
        html.matches("</aside>").count()
    );
}

#[test]
fn a_visible_secret_renders_marked() {
    let html = crate::markdown::render_to_safe_html(":::secret ab12cd\nThe door.\n:::\n");
    assert!(
        html.contains("<div class=\"lore-secret\" data-secret=\"ab12cd\">"),
        "{html}"
    );
}

#[test]
fn a_block_written_inside_a_list_still_balances() {
    let html = crate::markdown::render_to_safe_html("- item\n:::letter\nDear,\n:::\n- next\n");
    assert_eq!(
        html.matches("<aside").count(),
        html.matches("</aside>").count(),
        "{html}"
    );
    assert!(!html.contains("TFBLOCK"), "{html}");
}

#[test]
fn raw_html_in_a_block_is_still_escaped() {
    let html = crate::markdown::render_to_safe_html(":::letter\n<script>alert(1)</script>\n:::\n");
    assert!(!html.contains("<script>"), "{html}");
}

#[test]
fn a_save_by_someone_who_could_not_see_a_secret_keeps_it() {
    let before = "Open.\n\n:::secret ab12cd\nThe door.\n:::\n";
    let sent = "Open, edited.\n\n:::secret ab12cd\nForged.\n:::\n";
    let stored = keep_unseen_secrets(before, sent, |_| false);
    assert!(stored.contains("Open, edited."), "{stored}");
    assert!(stored.contains("The door."), "{stored}");
    assert!(!stored.contains("Forged."), "{stored}");
    assert_eq!(secret_keys(&stored), vec!["ab12cd".to_string()]);
    assert_eq!(keep_unseen_secrets(before, sent, |_| true), sent);
}
