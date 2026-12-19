//! Spec 121 (G5): every place outside the MCP gate where code acts
//! differently for an assistant is listed with why. A resolver that checks
//! the `McpCall` marker, or the scope of a read made as a Game Master's
//! character, could widen what an assistant may do without any MCP code
//! changing; this scan makes such a branch a reviewed, written-down choice.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::branch_sites::BRANCH_SITES;

/// What marks a branch: the assistant's call marker, and the character
/// read's scope (`auth::viewer`).
const MARKERS: &[&str] = &[
    "McpCall",
    "reading_as(",
    "reading_as_character(",
    "is_reading_as_player(",
];

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// Tests, and this table itself: its reasons name the markers they list.
fn is_test_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name == "branch_sites.rs"
        || name.ends_with("_tests.rs")
        || name == "tests.rs"
        || path.components().any(|c| c.as_os_str() == "tests")
}

fn scan(dir: &Path, root: &Path, out: &mut BTreeMap<String, usize>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            scan(&path, root, out);
        } else if name.ends_with(".rs") && !is_test_file(&path) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let lines = text
                .lines()
                .map(str::trim_start)
                .filter(|line| !line.starts_with("//"))
                .filter(|line| MARKERS.iter().any(|m| line.contains(m)))
                .count();
            if lines > 0 {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                out.insert(relative.to_string_lossy().replace('\\', "/"), lines);
            }
        }
    }
}

#[test]
fn every_assistant_branch_is_listed_with_a_reason() {
    let root = repository_root();
    let mut found = BTreeMap::new();
    for top in ["crates", "apps", "packs"] {
        scan(&root.join(top), &root, &mut found);
    }
    assert!(
        found.contains_key("crates/thunderforge-server/src/mcp/executor.rs"),
        "the scan found nothing it should: {found:?}"
    );
    let mut listed = BTreeMap::new();
    let mut wrong = Vec::new();
    for (path, lines, reason) in BRANCH_SITES {
        if reason.trim().is_empty() {
            wrong.push(format!("{path}: no reason"));
        }
        if listed.insert((*path).to_owned(), *lines).is_some() {
            wrong.push(format!("{path}: listed twice"));
        }
    }
    for (path, lines) in &found {
        match listed.get(path) {
            None => wrong.push(format!(
                "{path}: {lines} line(s) branch for assistants; list it in BRANCH_SITES with why"
            )),
            Some(n) if n != lines => wrong.push(format!(
                "{path}: {lines} line(s) branch for assistants, BRANCH_SITES says {n}; \
                 review the change and say why"
            )),
            Some(_) => {}
        }
    }
    for path in listed.keys() {
        if !found.contains_key(path) {
            wrong.push(format!("{path}: listed but branches no more; remove it"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
