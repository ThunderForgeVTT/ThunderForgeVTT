# Contract: Coverage Baseline and Published Numbers

## `packs/systems/dnd5e/rules-coverage.json` (the gate's baseline, R15)

```json
{
  "generatedBy": "node scripts/rules-coverage-metrics.mjs --write",
  "srd": { "source": "System Reference Document 5.2.1", "sha256": "<pdf hash from srd/*.json>" },
  "entries": { "condition:paralyzed": "runs", "spell:hold-person": "partly", "creature:troll": "runs" },
  "shares": {
    "condition":       { "total": 15,  "runs": 0, "partly": 0, "ruling": 0 },
    "spell":           { "total": 0,   "runs": 0, "partly": 0, "ruling": 0 },
    "spell_with_save": { "total": 0,   "runs": 0, "partly": 0, "ruling": 0 },
    "monster_ability": { "total": 0,   "runs": 0, "partly": 0, "ruling": 0 },
    "creature_traits": { "total": 0,   "applied": 0 }
  }
}
```

Statuses order `ruling < partly < runs`. The test
`packs/systems/dnd5e/server/src/rules_coverage_tests.rs` fails when:

- an entry in the baseline is missing from the shipped content, or its
  status is lower than the baseline's;
- any `runs` or `runs + partly` share is lower than the baseline's.

A rise never fails; the baseline is raised only by the `--write` command,
in its own commit.

## `marketing/rules-coverage.json` (published, FR-034)

Same envelope as the other marketing files:

```json
{
  "generatedAt": "2026-…",
  "generatedBy": "node scripts/rules-coverage-metrics.mjs --write",
  "passed": 0,
  "host": "…",
  "shares": { "…": "as above" },
  "successCriteria": {
    "SC-002": { "spellsWithSave": 0, "runOrPartly": 0, "percent": 0.0, "target": 80 },
    "SC-003": { "creaturesWithTraits": 0, "applied": 0, "percent": 0.0, "target": 95 }
  }
}
```

`passed` is the exit code of the coverage test run the script performs.
SC-003's denominator is the SRD creatures whose printed block has any
resistance, vulnerability or immunity line; "applied" means every printed
trait is in the creature's trait fields with no unread word.
