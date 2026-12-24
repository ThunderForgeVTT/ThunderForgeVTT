# SC-004 review sample (2026-12-22)

4 of the 4 5e entries (conditions and SRD 5.2.1 content) whose
status is "runs", chosen by `node scripts/rules-coverage-metrics.mjs --sample 50`
(seeded by the date).

Fewer than 50 entries run today, so this is all of them. An SRD spell or
creature keeps its descriptive text as a part no rule expresses, so it runs
partly at best; those are counted in `rules-coverage.json`, not sampled here.

For each: does the engine resolve it as the rule text says? A confident
wrong answer counts as a failure (SC-004: 0 failures). Mark each line
`[x] agrees` or `[ ] differs: <why>`.

## Paralyzed (condition:paralyzed)

- [ ] agrees

Rule text:

> Incapacitated and unable to move. Fails Strength and Dexterity saves, and a hit from within 5 feet is a Critical Hit.

Rules the engine runs:

```json
{
  "rolls": [
    {
      "on": "rolls_by",
      "kinds": [
        "check"
      ],
      "checks": [
        "saveStrength",
        "saveDexterity"
      ],
      "apply": "auto_fail"
    },
    {
      "on": "rolls_against",
      "kinds": [
        "to_hit"
      ],
      "apply": "advantage"
    },
    {
      "on": "rolls_against",
      "kinds": [
        "to_hit"
      ],
      "when": {
        "withinFeet": 5
      },
      "apply": "crit_on_hit"
    }
  ],
  "speed": {
    "set": 0
  },
  "implies": [
    "incapacitated"
  ]
}
```

## Poisoned (condition:poisoned)

- [ ] agrees

Rule text:

> Disadvantage on attack rolls and ability checks.

Rules the engine runs:

```json
{
  "rolls": [
    {
      "on": "rolls_by",
      "kinds": [
        "to_hit"
      ],
      "apply": "disadvantage"
    },
    {
      "on": "rolls_by",
      "kinds": [
        "check"
      ],
      "checkGroups": [
        "abilities",
        "skills"
      ],
      "apply": "disadvantage"
    }
  ]
}
```

## Restrained (condition:restrained)

- [ ] agrees

Rule text:

> Speed is 0. Attacks against it have Advantage, its own have Disadvantage, and so do its Dexterity saves.

Rules the engine runs:

```json
{
  "rolls": [
    {
      "on": "rolls_against",
      "kinds": [
        "to_hit"
      ],
      "apply": "advantage"
    },
    {
      "on": "rolls_by",
      "kinds": [
        "to_hit"
      ],
      "apply": "disadvantage"
    },
    {
      "on": "rolls_by",
      "kinds": [
        "check"
      ],
      "checks": [
        "saveDexterity"
      ],
      "apply": "disadvantage"
    }
  ],
  "speed": {
    "set": 0
  }
}
```

## Stunned (condition:stunned)

- [ ] agrees

Rule text:

> Incapacitated, fails Strength and Dexterity saves, and attacks against it have Advantage.

Rules the engine runs:

```json
{
  "rolls": [
    {
      "on": "rolls_by",
      "kinds": [
        "check"
      ],
      "checks": [
        "saveStrength",
        "saveDexterity"
      ],
      "apply": "auto_fail"
    },
    {
      "on": "rolls_against",
      "kinds": [
        "to_hit"
      ],
      "apply": "advantage"
    }
  ],
  "implies": [
    "incapacitated"
  ]
}
```

## Owner verdict

2026-12-23: the owner reviewed all four entries and found them correct ("looks good"). No entry was found wrong, so no status drops.
