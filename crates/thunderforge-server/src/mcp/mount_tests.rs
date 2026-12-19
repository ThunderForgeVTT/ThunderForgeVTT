use std::collections::BTreeSet;

use uuid::Uuid;

use super::*;

#[test]
fn the_public_host_is_allowed_with_its_port() {
    let hosts = allowed_hosts("https://vtt.example");
    assert!(hosts.contains(&"vtt.example".to_owned()));
    assert!(hosts.contains(&"vtt.example:443".to_owned()));
}

#[test]
fn loopback_is_allowed_in_a_debug_build() {
    if cfg!(debug_assertions) {
        assert!(allowed_hosts("https://vtt.example").contains(&"localhost".to_owned()));
    }
}

#[test]
fn the_metadata_names_the_resource_and_every_scope() {
    let metadata = protected_resource_metadata("https://vtt.example");
    assert_eq!(metadata["resource"], "https://vtt.example/mcp");
    assert_eq!(metadata["authorization_servers"][0], "https://vtt.example");
    assert_eq!(
        metadata["scopes_supported"].as_array().map(Vec::len),
        Some(SCOPES.len())
    );
}

#[test]
fn the_instructions_say_where_and_as_whom() {
    let gm_world = Uuid::new_v4();
    let played = Uuid::new_v4();
    let aldo = Uuid::new_v4();
    let text = instructions_text(
        "mira",
        "Claude",
        &scopes(&["world:read", "lore:write"]),
        &[
            WorldLine {
                name: "Hollowmere".into(),
                id: gm_world,
                perspective: Perspective::GameMaster,
                character: None,
                runs_world: true,
                capabilities: WorldCapabilities::default(),
            },
            WorldLine {
                name: "Saltmarsh".into(),
                id: played,
                perspective: Perspective::Character,
                character: Some(("Brother Aldo".into(), aldo)),
                runs_world: false,
                capabilities: WorldCapabilities::from_flags(true, false, true, false),
            },
        ],
    );
    assert!(text.starts_with("ThunderForge, for mira, via Claude.\n"));
    assert!(text.contains(&format!("- Hollowmere (id {gm_world}): as Game Master\n")));
    assert!(text.contains(&format!(
        "- Saltmarsh (id {played}): as Brother Aldo (character id {aldo}), reading only:\n  its Game Master has not allowed assistants to write there"
    )));
    assert!(text.contains("You cannot delete anything"));
}

fn scopes(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn one_world() -> Vec<WorldLine> {
    vec![WorldLine {
        name: "Hollowmere".into(),
        id: Uuid::new_v4(),
        perspective: Perspective::GameMaster,
        character: None,
        runs_world: true,
        capabilities: WorldCapabilities::default(),
    }]
}

/// Spec 121 (G2): the greeting is worded from what was granted. A
/// connection that may remove content is not told it cannot, and is asked
/// to check with the person first; one that may not is told so.
#[test]
fn a_connection_that_may_delete_is_not_told_it_cannot() {
    let may = instructions_text(
        "mira",
        "Claude",
        &scopes(&["world:read", "lore:write", "content:delete"]),
        &one_world(),
    );
    assert!(!may.contains("You cannot delete anything"), "{may}");
    assert!(may.contains("ask the person"), "{may}");
    assert!(may.contains("you cannot run the table") || may.contains("You cannot run the table"));

    let may_not = instructions_text(
        "mira",
        "Claude",
        &scopes(&["world:read", "lore:write"]),
        &one_world(),
    );
    assert!(may_not.contains("You cannot delete anything"), "{may_not}");
    assert!(!may_not.contains("ask the person"), "{may_not}");
}
