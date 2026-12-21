//! Which admin section a setting lives in (spec 115, research R2).
//!
//! The admin area is a page of sections named for an operator's jobs, not for
//! the registry's groups. A setting's home is decided by its group, here, and
//! sent with every resolved setting, so the web never keeps a second map that
//! could fall out of step with the declarations. A group nobody has given a
//! home lands in `other`, which the admin area shows only when it is not
//! empty: a new group is never unreachable, and the test below makes sure no
//! shipped group relies on that.

/// Every admin section id, in the order the admin area lists them.
pub const SECTION_IDS: &[&str] = &[
    "overview",
    "features",
    "identity",
    "sign-in",
    "mail",
    "storage",
    "image-generation",
    "assistants",
    "discord",
    "legal",
    "moderation",
    "play-pauses",
    "integrations",
    "telemetry",
    "all-settings",
    "other",
];

/// The section a group's settings live in.
pub fn section_for_group(group: &str) -> &'static str {
    match group {
        "Operator" | "Realm" | "Support" => "identity",
        "Access" => "sign-in",
        "Copyright notices" | "Legal prose" => "legal",
        "Mail" => "mail",
        "Storage" => "storage",
        "Image generation" => "image-generation",
        "Discord" => "discord",
        "Features" => "features",
        "GitHub applications" => "integrations",
        "Telemetry" => "telemetry",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::registry::declarations;

    /// SC-004: every shipped declaration has a home that is a real section,
    /// and none of them leans on the `other` fallback.
    #[test]
    fn every_declared_group_has_a_home() {
        for d in declarations() {
            let section = section_for_group(d.group);
            assert!(SECTION_IDS.contains(&section), "`{}`", d.key);
            assert_ne!(
                section, "other",
                "`{}` is in group `{}`, which has no home section",
                d.key, d.group
            );
        }
    }

    #[test]
    fn an_unknown_group_lands_in_other() {
        assert_eq!(section_for_group("Something new"), "other");
    }
}
