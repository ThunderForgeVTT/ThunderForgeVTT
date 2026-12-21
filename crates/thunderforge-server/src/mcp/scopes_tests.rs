use super::*;

#[test]
fn eleven_scopes_each_with_words() {
    assert_eq!(SCOPES.len(), 11);
    for (name, words) in SCOPES {
        assert!(!words.trim().is_empty(), "`{name}` has no words");
    }
}

#[test]
fn duplicates_collapse() {
    let scopes = parse_scopes("world:read lore:write world:read").unwrap();
    assert_eq!(
        scopes.into_iter().collect::<Vec<_>>(),
        vec!["lore:write".to_owned(), "world:read".to_owned()]
    );
}

#[test]
fn an_unknown_scope_refuses_the_request() {
    let error = parse_scopes("world:read tokens:move").unwrap_err();
    assert!(error.contains("tokens:move"), "{error}");
}

#[test]
fn nothing_asked_is_refused() {
    assert!(parse_scopes("   ").is_err());
}

#[test]
fn only_the_reads_are_reads() {
    assert!(!is_write(WORLD_READ));
    assert!(!is_write(CONNECTIONS_READ));
    assert!(is_write(CONNECTIONS_WRITE));
    for (name, _) in SCOPES.iter().filter(|(name, _)| !READS.contains(name)) {
        assert!(is_write(name), "`{name}` should be a write scope");
    }
    assert!(!is_write("admin:everything"));
}
