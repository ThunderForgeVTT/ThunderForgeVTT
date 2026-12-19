//! Spec 119's fixture character (contracts/reading-v2.md): every shape the
//! pilot export printed that spec 048's fixtures did not. Everyone here is
//! invented, and every description is in our own words.

use crate::characters::fighter_5;
use crate::generator::{Character, Persona, Spell, SpellLevel, Spellcasting};

/// A spell row with every column given.
#[allow(clippy::too_many_arguments)]
fn row(
    name: &'static str,
    source: &'static str,
    save_hit: &'static str,
    time: &'static str,
    range: &'static str,
    duration: &'static str,
    page: &'static str,
) -> Spell {
    Spell {
        // The export prints "O" in every row, prepared or not (spec 119 M9).
        prepared: "O",
        name,
        source,
        save_hit,
        time,
        range,
        components: "V,S",
        duration,
        page,
        notes: "",
    }
}

/// Spec 119's character: every shape the pilot export printed that spec
/// 048's fixtures did not, on an invented level 12 Wizard 11 / Cleric 1
/// (contracts/reading-v2.md). Every word of description is our own.
pub fn wizard11_cleric1() -> Character {
    let mut c = fighter_5();
    c.file = "wizard11-cleric1.pdf";
    c.name = "Orrin Vashcombe";
    c.class_level = "Wizard 11 / Cleric 1";
    c.level = 12;
    c.species = "Human";
    c.background = "Sage";
    c.alignment = "Neutral Good";
    c.xp = "(Milestone)";
    c.scores = [8, 14, 16, 20, 10, 12];
    c.save_proficient = [false, false, false, true, true, false];
    c.skills = vec![
        ("arcana", 'P'),
        ("history", 'E'),
        ("investigation", 'P'),
        ("religion", 'P'),
    ];
    c.armour_class = 15;
    c.max_hp = 75;
    c.speed = "30 ft. (Walking)";
    c.hit_dice = "11d6 + 1d8";
    c.senses = "";
    c.defenses = "";
    c.save_modifiers = "Advantage on CON saving throws that you make to maintain Concentration.";
    c.proficiencies = "=== ARMOR ===
Light Armor, Medium Armor, Shields

=== WEAPONS ===
Simple Weapons

=== TOOLS ===
Calligrapher's Supplies

=== LANGUAGES ===
Common, Draconic, Elvish";
    c.weapons = vec![
        (
            "Dagger",
            "+6",
            "1d4+2 Piercing",
            "Simple, Finesse, Light, Thrown, Range (20/60)",
        ),
        ("Fire Bolt", "+9", "3d10 Fire", "Cantrip, V/S"),
        ("Toll the Dead", "WIS 12", "2d8 Necrotic", "Cantrip, V/S"),
    ];
    c.actions = [
        "=== ACTIONS ===
Momentary Stasis • 5 / Long Rest
Standard Actions
   Attack, Dash, Disengage, Dodge, Help, Hide, Ready, Search, Use an Object",
        "=== REACTIONS ===
Chronal Shift • 2 / Long Rest",
    ];
    c.features = vec![
        "=== WIZARD FEATURES ===
* Spellcasting • PHB-2024 176
* Ritual Adept • PHB-2024 176
* Arcane Recovery • PHB-2024 177
After a short rest, win back a few spent spell slots.
   | 1 / Long Rest • Special
* Wizard Subclass • PHB-2024 177
   | Chronurgy Magic (EGtW)
* Chronal Shift • EGtW 185
Bend the moment after a roll, so that it is made again.
   | 2 / Long Rest • 1 Reaction
* 8: Ability Score Improvement • PHB-2024 177
Intelligence rises, and a quick mind adds its edge to your initiative",
        "rolls.
* Arcane Abeyance • EGtW 186
Fold a spell into a bead that someone else can break.
   | Arcane Abeyance : 1 / Short Rest • Special
* Convergent Future • EGtW 186
   | Proficiency Bonus / Long Rest • 1 Action
* Momentary  Stasis • EGtW 185
Hold a creature still for a heartbeat.
   | 5 / Long Rest • 1 Action",
        "=== CLERIC FEATURES ===
* Spellcasting • PHB-2024 69
* Divine Order • PHB-2024 70
   | Protector •
=== HUMAN TRAITS ===
* Resourceful • PHB-2024 186
* Skillful • PHB-2024 186
* Versatile • PHB-2024 186",
        "=== FEATS ===
* War Caster • PHB-2024 211
Keep your focus when struck, and answer a fleeing foe with a spell.
   | Reactive Spell: 1 Reaction
* Magic Initiate • PHB-2024 201",
        "=== BACKGROUND FEATURE ===
* Archive Access • BR 31
Libraries and their keepers open their doors to you, provided you return what you",
    ];
    c.coins = ["3", "18", "0", "412", "0"];
    c.weight_carried = "27 lb.";
    c.equipment = vec![
        ("Dagger", "1", "1 lb."),
        ("Quarterstaff", "1", "4 lb."),
        ("Dagger", "1", "1 lb."),
        ("Flask of Oil", "10", "10 lb."),
        ("Parchment", "10", "--"),
        ("Lucky Stone", "1", "2 lb."),
        ("Bell  of Quiet", "1", "1 lb."),
        ("Ring of Warding", "1", "--"),
        ("Lucky Stone", "1", "3 lb."),
        ("Spellbook", "1", "3 lb."),
        ("Component Pouch", "1", "2 lb."),
    ];
    c.attuned = vec!["Ring of Warding"];
    c.persona = Persona {
        age: "41",
        personality: "Counts the pages of every book twice, and keeps a candle lit for",
        ideals: "Knowledge. What is written down outlives us.",
        bonds: "The archive that trained him.",
        flaws: "Cannot leave a locked door alone.",
        allies: "The Quiet Library",
        notes: "Owes the archive three books.",
        ..Persona::default()
    };
    let level = |header, slots, spells| SpellLevel {
        header,
        slots,
        spells,
    };
    c.spells = Some(Spellcasting {
        class: "Wizard",
        ability: "INT",
        save_dc: "17",
        attack: "+9",
        levels: vec![
            level(
                "=== CANTRIPS ===",
                "(At Will)",
                vec![
                    row(
                        "Fire Bolt",
                        "Wizard",
                        "+9",
                        "1A",
                        "120 ft.",
                        "Instantaneous",
                        "PHB-2024 274",
                    ),
                    row(
                        "Mage Hand",
                        "Wizard",
                        "--",
                        "1A",
                        "30 ft.",
                        "1 minute",
                        "PHB-2024 293",
                    ),
                    row(
                        "Toll the Dead",
                        "Cleric",
                        "WIS 12",
                        "1A",
                        "60 ft.",
                        "Instantaneous",
                        "PHB-2024 331",
                    ),
                    row(
                        "Guidance",
                        "Cleric",
                        "--",
                        "1A",
                        "Touch",
                        "Concentration, up to 1 minute",
                        "PHB-2024 282",
                    ),
                ],
            ),
            level(
                "=== 1st LEVEL ===",
                "4 Slots OOOO",
                vec![
                    row(
                        "Alarm [R]",
                        "Wizard",
                        "--",
                        "11m",
                        "30 ft.",
                        "8 hours",
                        "PHB-2024 239",
                    ),
                    row(
                        "Shield",
                        "Wizard",
                        "--",
                        "1R",
                        "Self",
                        "1 round",
                        "PHB-2024 316",
                    ),
                    row(
                        "Healing Word",
                        "Cleric",
                        "--",
                        "1BA",
                        "60 ft.",
                        "Instantaneous",
                        "PHB-2024 284",
                    ),
                    row(
                        "Guiding Bolt",
                        "Cleric",
                        "+4",
                        "1A",
                        "120 ft.",
                        "1 round",
                        "PHB-2024 282",
                    ),
                    row(
                        "Find Familiar [R]",
                        "Wizard",
                        "--",
                        "1h + 10m",
                        "10 ft.",
                        "Instantaneous",
                        "PHB-2024 271",
                    ),
                    row(
                        "Detect Magic [R]",
                        "Wizard",
                        "--",
                        "1A + 10m",
                        "Self",
                        "Concentration, up to 10 minutes",
                        "PHB-2024 262",
                    ),
                    row(
                        "Identify [R]",
                        "Wizard",
                        "--",
                        "1m",
                        "Touch",
                        "Instantaneous",
                        "PHB-2024 287",
                    ),
                ],
            ),
            level(
                "=== 2nd LEVEL ===",
                "3 Slots OOO",
                vec![
                    row(
                        "Hold Person",
                        "Wizard",
                        "WIS 17",
                        "1A",
                        "60 ft.",
                        "Concentration, up to 1 minute",
                        "PHB-2024 286",
                    ),
                    row(
                        "Misty Step",
                        "Wizard",
                        "--",
                        "1BA",
                        "Self",
                        "Instantaneous",
                        "PHB-2024 298",
                    ),
                ],
            ),
            level(
                "=== 3rd LEVEL ===",
                "3 Slots OOO",
                vec![row(
                    "Vampiric Touch",
                    "Wizard",
                    "CON 17 / +9",
                    "1A",
                    "Self",
                    "Concentration, up to 1 minute",
                    "PHB-2024 337",
                )],
            ),
            level(
                "=== 4th LEVEL ===",
                "3 Slots OOO",
                vec![row(
                    "Banishment",
                    "Wizard",
                    "CHA 17",
                    "1A",
                    "60 ft.",
                    "Concentration, up to 1 minute",
                    "PHB-2024 246",
                )],
            ),
            level(
                "=== 5th LEVEL ===",
                "2 Slots OO",
                vec![row(
                    "Wall of Stone",
                    "Wizard",
                    "--",
                    "1A",
                    "120 ft.",
                    "Concentration, up to 10 minutes",
                    "PHB-2024 341",
                )],
            ),
            level(
                "=== 6th LEVEL ===",
                "1 Slot O",
                vec![row(
                    "Contingency",
                    "Wizard",
                    "--",
                    "1h + 10m",
                    "Self",
                    "10 days",
                    "PHB-2024 256",
                )],
            ),
        ],
    });
    c
}
