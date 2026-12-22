#!/usr/bin/env node
/**
 * Spec 126 T071 (R15, FR-034, contracts/coverage-json.md): how much of the
 * 5e pack's content the engine runs.
 *
 *   node scripts/rules-coverage-metrics.mjs            check against the baseline
 *   node scripts/rules-coverage-metrics.mjs --write    raise the baseline and
 *                                                      publish the numbers
 *   node scripts/rules-coverage-metrics.mjs --sample 50
 *                                                      write the SC-004 review
 *                                                      sample of "runs" entries
 *
 * The measuring is `packs/systems/dnd5e/server/src/rules_coverage_tests.rs`;
 * this runs it, and with `--write` stores what it measured as the baseline
 * (`packs/systems/dnd5e/rules-coverage.json`) and the published numbers
 * (`marketing/rules-coverage.json`). A baseline is raised in its own commit.
 */

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const baselinePath = path.join(root, "packs/systems/dnd5e/rules-coverage.json");
const marketingPath = path.join(root, "marketing/rules-coverage.json");
const samplePath = path.join(root, "specs/126-rules-that-act/sc-004-review.md");

const args = process.argv.slice(2);
const write = args.includes("--write");
const sampleAt = args.indexOf("--sample");
const sampleSize = sampleAt >= 0 ? Number(args[sampleAt + 1] ?? 50) : 0;

const out = path.join(
  mkdtempSync(path.join(os.tmpdir(), "rules-coverage-")),
  "now.json",
);
const command = "node scripts/rules-coverage-metrics.mjs --write";

function runTest() {
  const run = spawnSync(
    "cargo",
    [
      "test",
      "--quiet",
      "-p",
      "thunderforge-system-dnd5e",
      "--lib",
      "rules_coverage",
    ],
    {
      cwd: root,
      env: { ...process.env, RULES_COVERAGE_OUT: out },
      encoding: "utf8",
    },
  );
  return run;
}

const percent = (top, total) =>
  total === 0 ? 0 : Math.round((1000 * top) / total) / 10;

function successCriteria(shares) {
  const save = shares.spell_with_save;
  const traits = shares.creature_traits;
  return {
    "SC-002": {
      spellsWithSave: save.total,
      runOrPartly: save.runs + save.partly,
      percent: percent(save.runs + save.partly, save.total),
      target: 80,
    },
    "SC-003": {
      creaturesWithTraits: traits.total,
      applied: traits.applied,
      percent: percent(traits.applied, traits.total),
      target: 95,
    },
  };
}

/**
 * SC-004: a random 50 of the entries marked "runs", for the owner to read
 * against their rule text. Seeded by the date, so a rerun the same day
 * gives the same sample.
 */
function writeSample(now, size) {
  const spells = JSON.parse(
    readFileSync(
      path.join(root, "packs/systems/dnd5e/srd-spells.json"),
      "utf8",
    ),
  ).spells;
  const creatures = JSON.parse(
    readFileSync(
      path.join(root, "packs/systems/dnd5e/srd-creatures.json"),
      "utf8",
    ),
  ).creatures;
  const slug = (name) =>
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
  const manifest = JSON.parse(
    readFileSync(path.join(root, "packs/systems/dnd5e/system.json"), "utf8"),
  );
  const conditions = (manifest.conditions ?? []).map((c) => ({
    name: c.label ?? c.id,
    page: null,
    text: c.description ?? "",
    rules: c.effects ?? null,
  }));
  const byId = new Map([
    ...manifest.conditions.map((c, i) => [`condition:${c.id}`, conditions[i]]),
    ...spells.map((s) => [`spell:${slug(s.name)}`, s]),
    ...creatures.map((c) => [`creature:${slug(c.name)}`, c]),
  ]);
  const runs = Object.entries(now.entries)
    .filter(([id, status]) => status === "runs" && byId.has(id))
    .map(([id]) => id)
    .sort();
  const day = new Date().toISOString().slice(0, 10);
  const keyed = runs
    .map((id) => [
      createHash("sha256").update(`${day}:${id}`).digest("hex"),
      id,
    ])
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .slice(0, size)
    .map(([, id]) => id)
    .sort();
  const lines = [
    `# SC-004 review sample (${day})`,
    "",
    `${keyed.length} of the ${runs.length} 5e entries (conditions and SRD 5.2.1 content) whose`,
    `status is "runs", chosen by \`node scripts/rules-coverage-metrics.mjs --sample ${size}\``,
    "(seeded by the date).",
    "",
    ...(runs.length < size
      ? [
          `Fewer than ${size} entries run today, so this is all of them. An SRD spell or`,
          "creature keeps its descriptive text as a part no rule expresses, so it runs",
          "partly at best; those are counted in `rules-coverage.json`, not sampled here.",
          "",
        ]
      : []),
    "For each: does the engine resolve it as the rule text says? A confident",
    "wrong answer counts as a failure (SC-004: 0 failures). Mark each line",
    "`[x] agrees` or `[ ] differs: <why>`.",
    "",
  ];
  for (const id of keyed) {
    const entry = byId.get(id);
    const where = entry.page ? `, SRD p. ${entry.page}` : "";
    lines.push(`## ${entry.name} (${id}${where})`, "");
    lines.push("- [ ] agrees", "");
    lines.push("Rule text:", "", `> ${entry.text.replace(/\n/g, " ")}`, "");
    lines.push(
      "Rules the engine runs:",
      "",
      "```json",
      JSON.stringify(entry.rules, null, 2),
      "```",
      "",
    );
  }
  writeFileSync(samplePath, lines.join("\n"));
  console.log(
    `wrote ${path.relative(root, samplePath)} (${keyed.length} entries)`,
  );
}

const run = runTest();
let now;
try {
  now = JSON.parse(readFileSync(out, "utf8"));
} catch {
  process.stderr.write(run.stdout + run.stderr);
  console.error("the coverage test measured nothing; see its output above");
  process.exit(1);
}
const criteria = successCriteria(now.shares);
console.log(JSON.stringify(criteria, null, 2));

if (sampleSize > 0) {
  writeSample(now, sampleSize);
  process.exit(0);
}

if (!write) {
  if (run.status !== 0) process.stderr.write(run.stdout + run.stderr);
  process.exit(run.status ?? 1);
}

writeFileSync(baselinePath, `${JSON.stringify(now, null, 2)}\n`);
// Measured again against the baseline just written: `passed` is that run's
// verdict, not an assumption.
const verify = runTest();
const marketing = {
  generatedAt: new Date().toISOString(),
  generatedBy: command,
  measures:
    "spec 126 FR-034: the share of the 5e pack's conditions and SRD 5.2.1 content the engine runs",
  passed: verify.status === 0,
  host: {
    cpuCores: os.cpus().length,
    totalMemGiB: Math.round((os.totalmem() / 2 ** 30) * 10) / 10,
    platform: `${os.type()} ${os.release()}`,
  },
  srd: now.srd,
  shares: now.shares,
  successCriteria: criteria,
};
writeFileSync(marketingPath, `${JSON.stringify(marketing, null, 2)}\n`);
console.log(
  `wrote ${path.relative(root, baselinePath)} and ${path.relative(root, marketingPath)}`,
);
process.exit(verify.status ?? 1);
