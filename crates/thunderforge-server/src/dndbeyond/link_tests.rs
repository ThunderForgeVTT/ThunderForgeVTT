use super::*;

#[test]
fn a_character_link_names_its_id() {
    for link in [
        "https://www.dndbeyond.com/characters/170033219",
        "https://www.dndbeyond.com/characters/170033219/",
        "https://dndbeyond.com/characters/170033219",
        "https://www.dndbeyond.com/characters/170033219/aBcD-name",
        "https://www.dndbeyond.com/characters/170033219?x=1#frag",
        "  https://www.dndbeyond.com/characters/170033219  ",
        "www.dndbeyond.com/characters/170033219",
        "http://www.dndbeyond.com/characters/170033219",
    ] {
        assert_eq!(
            parse_link(link),
            Ok(Link::Character { id: 170033219 }),
            "{link}"
        );
    }
}

#[test]
fn a_direct_sheet_link_names_its_owner_and_id() {
    assert_eq!(
        parse_link("https://www.dndbeyond.com/sheet-pdfs/mbround18_170033219.pdf"),
        Ok(Link::Sheet {
            username: "mbround18".into(),
            id: 170033219
        })
    );
    // A username with an underscore splits at the last one.
    assert_eq!(
        parse_link("https://www.dndbeyond.com/sheet-pdfs/some_user_42.pdf"),
        Ok(Link::Sheet {
            username: "some_user".into(),
            id: 42
        })
    );
}

#[test]
fn every_other_address_is_refused() {
    for link in [
        "",
        "not a link",
        "https://www.dndbeyond.com/",
        "https://www.dndbeyond.com/campaigns/123",
        "https://www.dndbeyond.com/monsters/123-goblin",
        "https://www.dndbeyond.com/characters/builder",
        "https://www.dndbeyond.com/characters/",
        "https://www.dndbeyond.com/characters/12345678901234",
        "https://evil.example/characters/170033219",
        "https://www.dndbeyond.com.evil.example/characters/1",
        "https://user:pw@www.dndbeyond.com/characters/1",
        "https://www.dndbeyond.com:8443/characters/1",
        "ftp://www.dndbeyond.com/characters/1",
        "https://www.dndbeyond.com/sheet-pdfs/../etc/passwd_1.pdf",
        "https://www.dndbeyond.com/sheet-pdfs/name_1.pdf?x=1",
        "https://www.dndbeyond.com/sheet-pdfs/na me_1.pdf",
        "https://www.dndbeyond.com/sheet-pdfs/_1.pdf",
        "https://www.dndbeyond.com/sheet-pdfs/name_x.pdf",
        "javascript:alert(1)",
    ] {
        assert!(parse_link(link).is_err(), "accepted {link:?}");
    }
}

#[test]
fn the_canonical_link_and_the_sheet_address() {
    assert_eq!(
        canonical_link(170033219),
        "https://www.dndbeyond.com/characters/170033219"
    );
    assert_eq!(
        sheet_path("mbround18", 170033219).unwrap(),
        "/sheet-pdfs/mbround18_170033219.pdf"
    );
    assert!(sheet_path("bad name", 1).is_err());
    assert!(sheet_path("", 1).is_err());
}

#[test]
fn usernames_are_checked() {
    assert!(valid_username("mbround18"));
    assert!(valid_username("A.b-c_d"));
    assert!(!valid_username(""));
    assert!(!valid_username("has space"));
    assert!(!valid_username("slash/no"));
    assert!(!valid_username(&"x".repeat(65)));
}

#[test]
fn a_sheet_path_is_recognised_exactly() {
    assert!(is_sheet_path("/sheet-pdfs/mbround18_170033219.pdf"));
    assert!(!is_sheet_path("/sheet-pdfs/mbround18_170033219.pdf/x"));
    assert!(!is_sheet_path("/sheet-pdfs/mbround18-170033219.pdf"));
    assert!(!is_sheet_path("/characters/170033219"));
    assert!(!is_sheet_path("/sheet-pdfs/a_1.PDF"));
}
