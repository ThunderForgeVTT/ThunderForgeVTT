//! What the admin area's Features section shows: one card per feature
//! (spec 115 User Story 2, research R3).
//!
//! # Why a second list beside `FEATURES`
//!
//! [`super::features::FEATURES`] is the list of flags, and it is also what
//! members and visitors are told (`featureFlags`). A card is the operator's
//! view of a feature: what it does, what it needs, what switching it changes,
//! and which admin sections belong to it. Mail and telemetry have cards and are
//! not flags members are told about, so folding cards into `FEATURES` would
//! widen that public read. The tests below tie the two together: every flag has
//! a card, and every card's switch is a declared boolean.
//!
//! # Declared once
//!
//! FR-013: the name, description, dependencies, effect text and owned sections
//! live here and nowhere else. The admin navigation hides a section because a
//! card that owns it is off, so the web keeps no list of owners of its own.

use super::registry::{Capability, Kind, declaration};
use super::resolver::{Settings, Source};
use super::validate::parse_bool;

/// One feature, as an operator meets it.
#[derive(Debug, Clone, Copy)]
pub struct FeatureCard {
    pub id: &'static str,
    /// The declared boolean that switches it.
    pub switch_key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Other cards switched on with this one (owner, 2026-12-17).
    pub needs: &'static [&'static str],
    /// What must already work before it can be switched on.
    pub needs_capabilities: &'static [Capability],
    pub when_on: &'static str,
    pub when_off: &'static str,
    /// Admin section ids hidden while the card is off.
    pub sections: &'static [&'static str],
    /// The guided setup offered the first time it is switched on.
    pub guided_setup: Option<&'static str>,
    /// Environment variables that, when they say off, lock the card off.
    pub locked_off_by: &'static [&'static str],
}

pub const FEATURE_CARDS: &[FeatureCard] = &[
    FeatureCard {
        id: "image-generation",
        switch_key: "feature.image_generation",
        name: "Image generation",
        description: "Members connect their own local AI suite and generate pictures on their own GPU for the characters, lore, worlds and scenes they may already change.",
        needs: &[],
        needs_capabilities: &[Capability::StoreAssets],
        when_on: "Members see Generate beside pictures they may change, and can connect a local AI suite from their profile.",
        when_off: "Members no longer see Generate and cannot connect a suite. A picture being made is given up; pictures already made can still be used or discarded for their 24 hours. Its limits and records are kept.",
        sections: &["image-generation"],
        guided_setup: Some("image-generation"),
        locked_off_by: &[],
    },
    FeatureCard {
        id: "ai-assistants",
        switch_key: "feature.ai_assistants",
        name: "AI assistants",
        description: "Members connect an AI assistant through MCP to fill in lore, characters and other content, within what each world's Game Master allows.",
        needs: &[],
        needs_capabilities: &[],
        when_on: "Members can connect an assistant from their profile.",
        when_off: "Connected assistants are refused from their next request. What they already wrote stays.",
        sections: &["assistants"],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "book-import",
        switch_key: "feature.book_import",
        name: "Book import",
        description: "Members read a source book into their library.",
        needs: &[],
        needs_capabilities: &[Capability::StoreAssets],
        when_on: "The library offers an importer.",
        when_off: "The library offers no importer. Books already imported stay.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "sheet-import",
        switch_key: "feature.sheet_import",
        name: "Character sheet import",
        description: "A player brings a character in from an exported character sheet PDF, onto a character they hold in a world.",
        needs: &[],
        needs_capabilities: &[Capability::StoreAssets],
        when_on: "Players see Import from a sheet on characters they hold.",
        when_off: "Players no longer see Import from a sheet. Characters already imported stay as they are.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "dndbeyond-import",
        switch_key: "feature.dndbeyond_import",
        name: "D&D Beyond import",
        description: "Members bring a character in from its D&D Beyond link: this server fetches that character's exported sheet PDF from D&D Beyond, on request, under D&D Beyond's terms.",
        needs: &["sheet-import"],
        needs_capabilities: &[Capability::StoreAssets],
        when_on: "Members can save a D&D Beyond username on Connections, paste a character link on an actor, and resync it later.",
        when_off: "Link imports and resyncs stop, and imports waiting for review are cancelled. Saved usernames and actor links stay, unused; uploading a PDF still works.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "connection-sharing",
        switch_key: "feature.connection_sharing",
        name: "Shared generators",
        description: "Members share their connected image generators with worlds they are in, and the world's members ask them for pictures under the sharer's rules.",
        needs: &["image-generation"],
        needs_capabilities: &[],
        when_on: "A generator's card on Connections offers Share with a world, and the Generate dialog offers the generators shared with the world.",
        when_off: "Nobody can share a generator or ask a shared one; pictures already asked for are not taken. Shares are kept, dormant, and resume when it is switched back on.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "picture-references",
        switch_key: "feature.picture_references",
        name: "Consistent pictures",
        description: "Characters keep an approved reference sheet and locations keep approved views, and new pictures can be painted from them so the same person or place looks the same each time.",
        needs: &["image-generation"],
        needs_capabilities: &[],
        when_on: "Character and location pages offer reference pictures, and the Generate dialog offers to use them with a generator that can.",
        when_off: "No reference picture can be made, changed or used. Approved ones are kept, dormant, until it is switched back on.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "discord",
        switch_key: "feature.discord_companion",
        name: "Discord",
        description: "The Discord companion, a separate program holding your Discord application's bot token, connects this instance to Discord servers: Game Masters register a world in a server and invite through it, and players link Discord and roll from it.",
        needs: &[],
        needs_capabilities: &[],
        when_on: "Game Masters see Discord on each world's Connections page, members can link Discord on their own Connections page, and the companion's requests are decided.",
        when_off: "No Discord option appears and every request from the companion is refused. Links, registrations and choices are kept, dormant, until it is switched back on.",
        sections: &["discord"],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "demo",
        switch_key: "feature.demo",
        name: "Public demo",
        description: "Anyone, signed in or not, opens a demo world at /demo. It runs in their browser and writes nothing to this instance.",
        needs: &[],
        needs_capabilities: &[],
        when_on: "The sign-in page links to the demo, and /demo opens it.",
        when_off: "The demo link goes away and /demo is refused.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "download-in-parts",
        switch_key: "feature.download_in_parts",
        name: "Downloading in parts",
        description: "Browsers fetch a large scene, asset or engine file in several parts that resume after a dropped connection.",
        needs: &[],
        needs_capabilities: &[],
        when_on: "Large files resume where they stopped after a dropped connection.",
        when_off: "Large files download in one piece and start again after a dropped connection.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &[],
    },
    FeatureCard {
        id: "mail",
        switch_key: "mail.enabled",
        name: "Mail",
        description: "The instance sends mail: invitations, sign-in links and notices.",
        needs: &[],
        needs_capabilities: &[],
        when_on: "Messages are sent through the mail server set up under Mail.",
        when_off: "Nothing is sent; messages wait in the outbox rather than being discarded. Invitations can still be shared as links.",
        sections: &["mail"],
        guided_setup: Some("mail"),
        locked_off_by: &[],
    },
    FeatureCard {
        id: "telemetry",
        switch_key: "telemetry.enabled",
        name: "Telemetry",
        description: "Anonymous errors, timings and counts go to where the environment sends them, so problems on this instance are seen. Nothing anyone typed, named or uploaded is sent.",
        needs: &[],
        needs_capabilities: &[],
        when_on: "The server reports again from its next export, and browsers load telemetry from their next page.",
        when_off: "The server sends nothing from its next export, and browsers load no telemetry code from their next page.",
        sections: &[],
        guided_setup: None,
        locked_off_by: &["TELEMETRY"],
    },
];

pub fn card(id: &str) -> Option<&'static FeatureCard> {
    FEATURE_CARDS.iter().find(|c| c.id == id)
}

pub fn card_for_switch(key: &str) -> Option<&'static FeatureCard> {
    FEATURE_CARDS.iter().find(|c| c.switch_key == key)
}

/// Whether a card's switch reads on.
pub fn is_on(settings: &Settings, card: &FeatureCard) -> bool {
    settings
        .value(card.switch_key)
        .and_then(parse_bool)
        .unwrap_or(false)
}

/// The environment variable (and what it says) that locks a card off, if any.
pub fn locked_off_by(card: &FeatureCard) -> Option<String> {
    card.locked_off_by.iter().find_map(|name| {
        let value = super::registry::read_env(name)?;
        (parse_bool(&value) == Some(false)).then(|| format!("{name}={value}"))
    })
}

/// The cards `id` needs, transitively, in an order that switches a need on
/// before what needs it. `id` itself is not included.
pub fn needs_closure(cards: &[FeatureCard], id: &str) -> Vec<&'static str> {
    fn visit(cards: &[FeatureCard], id: &str, out: &mut Vec<&'static str>, path: &mut Vec<String>) {
        let Some(card) = cards.iter().find(|c| c.id == id) else {
            return;
        };
        for need in card.needs {
            if path.iter().any(|p| p == need) || out.contains(need) {
                continue;
            }
            path.push((*need).to_string());
            visit(cards, need, out, path);
            path.pop();
            out.push(need);
        }
    }
    let mut out = Vec::new();
    visit(cards, id, &mut out, &mut vec![id.to_string()]);
    out
}

/// The switch's source, for the card.
pub fn switch_source(settings: &Settings, card: &FeatureCard) -> (Source, Option<&'static str>) {
    settings
        .get(card.switch_key)
        .map(|r| (r.source, r.fixed_by))
        .unwrap_or((Source::Default, None))
}

/// Whether `key` is a boolean a card could use as its switch.
pub fn is_switchable_boolean(key: &str) -> bool {
    declaration(key).is_some_and(|d| d.kind == Kind::Bool && !d.secret && d.default.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::features::FEATURES;
    use crate::settings::sections::SECTION_IDS;

    #[test]
    fn every_flag_has_a_card() {
        for feature in FEATURES {
            assert!(
                card_for_switch(feature.key).is_some(),
                "`{}` is a flag with no card in the Features section",
                feature.key
            );
        }
    }

    #[test]
    fn every_card_is_complete_and_unique() {
        for (i, c) in FEATURE_CARDS.iter().enumerate() {
            assert!(is_switchable_boolean(c.switch_key), "`{}`", c.id);
            assert!(
                !c.name.is_empty() && !c.description.is_empty(),
                "`{}`",
                c.id
            );
            assert!(
                !c.when_on.is_empty() && !c.when_off.is_empty(),
                "`{}`",
                c.id
            );
            for s in c.sections {
                assert!(SECTION_IDS.contains(s), "`{}` owns unknown `{s}`", c.id);
            }
            for n in c.needs {
                assert!(card(n).is_some(), "`{}` needs unknown `{n}`", c.id);
                assert!(
                    !needs_closure(FEATURE_CARDS, n).contains(&c.id),
                    "cycle at `{}`",
                    c.id
                );
            }
            assert!(
                FEATURE_CARDS[i + 1..]
                    .iter()
                    .all(|o| o.id != c.id && o.switch_key != c.switch_key),
                "`{}` is listed twice",
                c.id
            );
        }
    }

    const fn test_card(id: &'static str, needs: &'static [&'static str]) -> FeatureCard {
        FeatureCard {
            id,
            switch_key: "feature.demo",
            name: "t",
            description: "t",
            needs,
            needs_capabilities: &[],
            when_on: "t",
            when_off: "t",
            sections: &[],
            guided_setup: None,
            locked_off_by: &[],
        }
    }

    #[test]
    fn needs_come_before_what_needs_them_and_once_each() {
        let cards = [
            test_card("a", &["b", "c"]),
            test_card("b", &["c"]),
            test_card("c", &[]),
        ];
        assert_eq!(needs_closure(&cards, "a"), vec!["c", "b"]);
        assert_eq!(needs_closure(&cards, "c"), Vec::<&str>::new());
    }

    #[test]
    fn a_cycle_does_not_loop() {
        let cards = [test_card("a", &["b"]), test_card("b", &["a"])];
        assert_eq!(needs_closure(&cards, "a"), vec!["b"]);
    }

    #[test]
    fn telemetry_false_locks_the_card_off_and_true_does_not() {
        let telemetry = card("telemetry").unwrap();
        crate::settings::test_env::thread_env(&[("TELEMETRY", Some("false"))], || {
            assert_eq!(locked_off_by(telemetry).as_deref(), Some("TELEMETRY=false"));
        });
        crate::settings::test_env::thread_env(&[("TELEMETRY", Some("true"))], || {
            assert_eq!(locked_off_by(telemetry), None);
        });
    }
}
