//! Spec 122's fixture pair (research R10): two invented level 12
//! barbarians of different species whose sheets print the same rules with
//! their own numbers and their own choices. Every description is in our own
//! words; only the shapes follow what the export printed on the owner's
//! party's sheets.

use crate::characters::fighter_5;
use crate::generator::{Character, Persona};

/// The first barbarian, a Stonekin.
pub fn barbarian_12() -> Character {
    let mut c = fighter_5();
    c.file = "barbarian12.pdf";
    c.name = "Hask Morrow";
    c.class_level = "Barbarian 12";
    c.level = 12;
    c.species = "Stonekin";
    c.background = "Farmer";
    c.alignment = "Chaotic Good";
    c.xp = "(Milestone)";
    c.scores = [18, 14, 16, 8, 12, 10];
    c.save_proficient = [true, false, true, false, false, false];
    c.armour_class = 16;
    c.max_hp = 130;
    c.hit_dice = "12d12";
    // The export leaves "saving throws" out when a modifier's condition does
    // not name them itself: two spaces where the words would be (R1).
    c.save_modifiers = "Advantage on DEX  unless you are Stunned.\nAdvantage against being charmed";
    // Kind first, one kind per line (R6).
    c.defenses = "Resistances - Fire\nImmunities - Poisoned, Bad Omens";
    c.weapons = vec![
        (
            "Longsword",
            "+8",
            "1d8+4 Slashing",
            "Martial, Versatile, Sap",
        ),
        ("Unarmed Strike", "+8", "5 Bludgeoning", ""),
    ];
    c.features = vec![
        "=== BARBARIAN FEATURES ===
* Rage • PHB-2024 51
* Unarmored Defense • PHB-2024 51
Without armour your AC is 16, and a shield still adds to it.
* Weapon Mastery • PHB-2024 52
You know the mastery of 4 weapon kinds, and may swap one after a long rest.
* Danger Sense • PHB-2024 52
Dexterity saves come easier while you can still act.
* Relentless Rage • PHB-2024 53
Dropping to 0 HP while raging, a DC 10 Con. save leaves you at 24 HP instead.
   | Rage: Relentless Rage: Special",
        "=== STONEKIN TRAITS ===
* Speed • PHB-2024 192
You walk 35 ft. a turn on stout legs.
* Languages • PHB-2024 37
You speak Common and one tongue of your choosing.
* Mountain Boon • PHB-2024 192
You draw on one gift of your mountain forebears.
   | Granite Hide (Stone Gift) •
You shrug off part of a blow that lands.
      | 4 / Long Rest • 1 Reaction",
        "=== FEATS ===
* Weapon Mastery • PHB-2024 52
   | Halberd (Cleave) •
Cleave: a halberd hit lets you swing again at a second foe beside the first.
   | Light Hammer (Nick) •
Nick: the light weapon's extra swing joins your Attack action.
   | Cleave (Halberd): 1 Action
   | Nick (Light Hammer): 1 Action
* 4: Weapon Mastery • PHB-2024
   | Spear (Sap) •
Sap: a creature you hit with the spear falters on its next attack.
   | Sap (Spear): 1 Action",
    ];
    c.persona = Persona::default();
    c
}

/// Her rival, a Cinderborn: the same rules, his own numbers and choices.
pub fn barbarian_12_twin() -> Character {
    let mut c = barbarian_12();
    c.file = "barbarian12-twin.pdf";
    c.name = "Ovel Tarn";
    c.species = "Cinderborn";
    c.scores = [20, 14, 16, 8, 12, 10];
    c.armour_class = 17;
    c.save_modifiers = "Disadvantage on WIS  while you are frightened.";
    c.defenses = "Immunities - Stray Thoughts";
    c.weapons = vec![
        (
            "Longsword",
            "+9",
            "1d8+5 Slashing",
            "Martial, Versatile, Sap",
        ),
        ("Unarmed Strike", "+9", "6 Bludgeoning", ""),
    ];
    c.features = vec![
        "=== BARBARIAN FEATURES ===
* Rage • PHB-2024 51
* Unarmored Defense • PHB-2024 51
Without armour your AC is 17, and a shield still adds to it.
* Weapon Mastery • PHB-2024 52
You know the mastery of 3 weapon kinds, and may swap one after a long rest.
* Danger Sense • PHB-2024 52
Dexterity saves come easier while you can still act.
* Relentless Rage • PHB-2024 53
Dropping to 0 HP while raging, a DC 10 Con. save leaves you at 26 HP instead.
   | Rage: Relentless Rage: Special",
        "=== CINDERBORN SPECIES TRAITS ===
* Speed • PHB-2024 190
You move 30 ft. a turn, embers trailing.
* Languages • PHB-2024 37
You speak Common and the crackling speech of fire.",
        "=== FEATS ===
* Weapon Mastery • PHB-2024 52
   | Greatsword (Graze) •
Graze: a greatsword miss still scorches the target for your Strength.
   | Graze (Greatsword): 1 Action",
    ];
    c
}
