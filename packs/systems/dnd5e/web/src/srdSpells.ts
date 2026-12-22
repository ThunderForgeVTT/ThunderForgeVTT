/**
 * Spec 126 FR-036: the System Reference Document 5.2.1's spells, as
 * `srd-spells.json` holds them, generated from the PDF by
 * `scripts/srd/generate.mjs` and never edited by hand. Each carries the
 * rules its text was read into, so a spell added to a world runs (or runs
 * in part) at the table without anyone writing its rules.
 *
 * Loaded by `AbilityCatalogue.ts` through a dynamic import: its own chunk.
 */

import type {
  AbilityCatalogue,
  AbilityCatalogueEntry,
} from "@thunderforge/host";
import file from "../../srd-spells.json";

/** One spell, as `srd-spells.json` has it. */
export interface SrdSpell {
  name: string;
  page: number;
  castingTime: string | null;
  range: string | null;
  components: string | null;
  duration: string | null;
  text: string;
  rules: unknown;
}

const SPELLS = file.spells as unknown as SrdSpell[];

/** 3 for `Level 3 Evocation (Wizard)`, 0 for a cantrip, else null. */
export function levelOf(text: string): number | null {
  if (/^\s*\w+ Cantrip\b/.test(text)) return 0;
  const match = /^\s*Level (\d)\b/.exec(text);
  return match ? Number(match[1]) : null;
}

export function descriptionOf(spell: SrdSpell): string {
  const lines = [
    spell.castingTime ? `Casting Time: ${spell.castingTime}` : null,
    spell.range ? `Range: ${spell.range}` : null,
    spell.components ? `Components: ${spell.components}` : null,
    spell.duration ? `Duration: ${spell.duration}` : null,
  ].filter(Boolean);
  return `${lines.join("\n")}\n\n${spell.text}\n\nSRD 5.2.1, p. ${spell.page}.`;
}

const abilities: AbilityCatalogueEntry[] = SPELLS.map((spell) => {
  const grade = levelOf(spell.text);
  return {
    id: `srd-${spell.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`,
    name: spell.name,
    classification: "spell",
    grade,
    summary: [
      grade === null ? null : grade === 0 ? "Cantrip" : `Level ${grade}`,
      spell.castingTime,
      spell.range,
    ]
      .filter(Boolean)
      .join(" · "),
    description: descriptionOf(spell),
    rules: spell.rules,
  };
});

const catalogue: AbilityCatalogue = {
  attribution: file.attribution,
  abilities,
};

export default catalogue;
