#!/usr/bin/env node
/**
 * Spec 126 T067: the 5e pack's SRD 5.2.1 spells and creatures, read out of
 * the official PDF by the import reader itself and never typed by hand.
 *
 *   node scripts/srd/generate.mjs [path/to/SRD_CC_v5.2.1.pdf]
 *
 * The PDF stays in a checkout's gitignored `research/srd-5.2.1/` (see
 * docs/source_guidelines.md, which records its SHA-256); a PDF with any other
 * hash is refused. The reader is `crates/thunderforge-pdf/examples/read_book.rs`:
 * the same line assembly, patterns and phrases a Game Master's import runs.
 *
 * Writes:
 * - packs/systems/dnd5e/srd-spells.json and srd-creatures.json, each with the
 *   source, licence, verbatim attribution, the PDF's hash and generatedBy;
 * - the four trait arrays of the hand-checked stat-blocks.json creatures,
 *   merged from the generated ones (by name), so they are never typed either.
 *
 * A fix to what comes out is a reader, pattern or phrase change and a rerun:
 * never an edit to the generated files.
 */
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const PACK = join(ROOT, "packs/systems/dnd5e");
const PDF_SHA256 =
  "8974902d109d6e63672d7c490bde9ccf052410503d9cfa768237154fbc5e3d87";
const pdf = resolve(
  process.argv[2] ?? join(ROOT, "research/srd-5.2.1/SRD_CC_v5.2.1.pdf"),
);

const hash = createHash("sha256").update(readFileSync(pdf)).digest("hex");
if (hash !== PDF_SHA256) {
  console.error(
    `refused: ${pdf} has SHA-256 ${hash}, not the SRD 5.2.1 recorded in docs/source_guidelines.md`,
  );
  process.exit(1);
}

const manifestPath = join(PACK, "system.json");
const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
const read = JSON.parse(
  execFileSync(
    "cargo",
    [
      "run",
      "--quiet",
      "-p",
      "thunderforge-pdf",
      "--example",
      "read_book",
      "--",
      pdf,
      manifestPath,
    ],
    { cwd: ROOT, maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"] },
  ),
);

const header = {
  source: "System Reference Document 5.2.1",
  licenseName: manifest.legal.licenseName,
  attribution: manifest.legal.attributionText,
  pdfSha256: PDF_SHA256,
  generatedBy: "scripts/srd/generate.mjs",
};

/** A name as the book sets it, in title case where it is set in capitals. */
// A name set wholly in capitals (the first spell's heading) is written as
// every other name is: each word capitalised.
const named = (name) => {
  const flat = name.replace(/\s+/g, " ").trim();
  if (flat.length < 4 || flat !== flat.toUpperCase()) return flat;
  return flat
    .toLowerCase()
    .replace(
      /(^|[\s/-])(\p{L})/gu,
      (_, at, letter) => at + letter.toUpperCase(),
    );
};
const valueOf = (entry, key) => {
  const v = entry.values[key];
  return v && v.state !== "unread" ? v.value : null;
};
const sortByName = (a, b) => a.name.localeCompare(b.name);

// A name the reader was sure of, set as a name: an entry whose name is a
// line of the sentence beside it (two columns read across) is named here
// and left out, never guessed at.
const unnamed = [];
const cleanlyNamed = ({ entry }) => {
  const name = named(entry.name);
  const clean =
    entry.nameState === "clear" && /^[A-Z]/.test(name) && !/[.,;:]$/.test(name);
  if (!clean) unnamed.push(`${entry.kind} p.${entry.page}: ${name}`);
  return clean;
};

/** Later duplicates (a name repeated in an index or a sidebar) are dropped. */
function unique(list) {
  const seen = new Set();
  return list.filter((item) => {
    const key = item.name.toLowerCase();
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

// A spell block prints a casting time, range, components and duration; a
// rules page that names those headings reads two at most. Three of four
// keeps a spell whose layout hid one field from the reader.
const notSpells = [];
const isSpellBlock = ({ entry }) => {
  const read = ["castingTime", "range", "components", "duration"].filter(
    (key) => valueOf(entry, key) !== null,
  ).length;
  if (read < 3) notSpells.push(named(entry.name));
  return read >= 3;
};

const spells = unique(
  read.entries
    .filter(({ entry }) => entry.kind === "spell")
    .filter(cleanlyNamed)
    .filter(isSpellBlock)
    .map(({ entry, rules }) => ({
      name: named(entry.name),
      page: entry.page,
      castingTime: valueOf(entry, "castingTime"),
      range: valueOf(entry, "range"),
      components: valueOf(entry, "components"),
      duration: valueOf(entry, "duration"),
      text: entry.text,
      rules,
    })),
).sort(sortByName);

const traitsOf = (traits) => {
  const split = (key) =>
    traits[key] ?? { damageTypes: [], conditions: [], unknown: [] };
  const immunities = split("immunities");
  const unread = [
    ...split("resistances").unknown,
    ...split("vulnerabilities").unknown,
    ...immunities.unknown,
  ];
  return {
    resistances: split("resistances").damageTypes,
    vulnerabilities: split("vulnerabilities").damageTypes,
    immunities: immunities.damageTypes,
    conditionImmunities: immunities.conditions,
    ...(unread.length > 0 ? { unreadTraits: unread } : {}),
  };
};

// A stat block prints an armour class, hit points and a challenge. An anchor
// that matched without all three is a rules page talking about armour
// class, and is named here rather than shipped.
const notStatBlocks = [];
const isStatBlock = ({ entry }) => {
  const all = ["armorClass", "hitPoints", "challenge"].every(
    (key) => valueOf(entry, key) !== null,
  );
  if (!all) notStatBlocks.push(named(entry.name));
  return all;
};

// The six scores as the block prints them: `STR 10 +0 +0`, sometimes
// letter-spaced (`S TR21`) or in mixed case (`Con22`). Written only when all
// six were printed: a text layer that lost a score (`DEX +2 +2`) leaves the
// modifier, which cannot say which of two scores it came from.
const ABILITIES = {
  STR: "strength",
  DEX: "dexterity",
  CON: "constitution",
  INT: "intelligence",
  WIS: "wisdom",
  CHA: "charisma",
};
const SCORE =
  /\b(S ?T ?R|D ?E ?X|C ?O ?N|I ?N ?T|W ?I ?S|C ?H ?A)\s*(\d{1,2})\s+[+−-]\d+\s+[+−-]\d+/gi;
const unreadScores = [];
function scoresOf(name, text) {
  const scores = {};
  for (const [, label, score] of text.matchAll(SCORE)) {
    const key = ABILITIES[label.replace(/ /g, "").toUpperCase()];
    if (key in scores) return unread();
    scores[key] = Number(score);
  }
  return Object.keys(scores).length === 6
    ? { abilityScores: scores }
    : unread();
  function unread() {
    unreadScores.push(name);
    return {};
  }
}

const creatures = unique(
  read.entries
    .filter(({ entry }) => entry.kind === "creature")
    .filter(cleanlyNamed)
    .filter(isStatBlock)
    .map(({ entry, rules, traits }) => ({
      name: named(entry.name),
      page: entry.page,
      armorClass: valueOf(entry, "armorClass"),
      hitPoints: valueOf(entry, "hitPoints"),
      speed: valueOf(entry, "speed"),
      challenge: valueOf(entry, "challenge"),
      ...scoresOf(named(entry.name), entry.text ?? ""),
      ...traitsOf(traits),
      text: entry.text,
      rules,
    })),
).sort(sortByName);

const write = (file, body) =>
  writeFileSync(join(PACK, file), `${JSON.stringify(body, null, 2)}\n`);
write("srd-spells.json", { ...header, spells });
write("srd-creatures.json", { ...header, creatures });

// The hand-checked blocks take their trait arrays from the generated
// creatures, matched by name.
const blocksPath = join(PACK, "stat-blocks.json");
const blocks = JSON.parse(readFileSync(blocksPath, "utf8"));
const byName = new Map(creatures.map((c) => [c.name.toLowerCase(), c]));
const missing = [];
for (const block of blocks.blocks) {
  const found = byName.get(block.name.toLowerCase());
  if (!found) {
    missing.push(block.name);
    continue;
  }
  block.resistances = found.resistances;
  block.vulnerabilities = found.vulnerabilities;
  block.immunities = found.immunities;
  block.conditionImmunities = found.conditionImmunities;
}
writeFileSync(blocksPath, `${JSON.stringify(blocks, null, 2)}\n`);

console.error(
  `not read cleanly enough to name: ${unnamed.join(" | ") || "none"}`,
);
console.error(
  `not spell blocks (fewer than 3 of 4 fields): ${notSpells.join(" | ") || "none"}`,
);
console.error(
  `not stat blocks (no AC, HP and CR): ${notStatBlocks.join(" | ") || "none"}`,
);
console.error(
  `ability scores not all printed (none written): ${unreadScores.join(" | ") || "none"}`,
);
console.error(
  `${spells.length} spells, ${creatures.length} creatures; stat blocks without a generated match: ${missing.join(", ") || "none"}`,
);
if (missing.length > 0) process.exit(1);
