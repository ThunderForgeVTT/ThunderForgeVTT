# Contract: GraphQL, MCP and Events

Every mutation authorises on the server (Constitution III). "Controller" is
spec 046's: the players bound to the token's actor, or a GM.

## Queries and fields

| Field | Who | MCP | Returns |
|---|---|---|---|
| `WorldAbility.rulesStatus`, `WorldItem.rulesStatus`, `CompendiumEntry.rulesStatus`, `SystemCondition.rulesStatus` | whoever may read the entry | `world:read` (on the parent tools) | `RulesStatus { status: RUNS\|PARTLY\|RULING, unexpressed: [{ text, missingKind }], markedByGm, sourcePage }` |
| `SystemCondition.effects`, `.levels`, `.ruling` | world members | `world:read` (via `worldSystemConditions`) | the declaration, for reminders |
| `worldRulesCoverage(worldId)` | GMs | `world:read`, GM-only like the page | `{ kinds: [{ kind, runs, partly, ruling, markedByGm, total }], missing: [{ missingKind, entries }] }` |
| `WorldAbility.rules`, `WorldItem.rules` | readers of the entry | `world:read` | `RulesBlock` (JSON scalar, listed in `JSON_ARGUMENTS`/answers with reason) |
| `sceneSaves(sceneId, before)` | world members, redacted per visibility | not exposed (R5, play-time) | saves newest first, as `sceneAttacks` |
| `ActorConditions.held` | world members | existing | gains `sources: [{ sourceKey, effectName? }]`, `level`, `implied: [conditionId]` |
| `Offer` | existing | existing | gains `kind` values, `rolledAmount`, `parts`, `conditionId`, `level`, `save { ability, dc, total, outcome, reasons }` |
| `Attack` | existing | existing | `outcome: CRITICAL`, `reasons` from facets (why it crit, and the damage mode) |
| `World.criticalDamage` | world members | `world:read` (on `world`) | `{ mode, isDefault }`, null when the system declares no criticals |

## Mutations

| Mutation | Who | MCP | Notes |
|---|---|---|---|
| `callForSave(input: { worldId, sceneId, casterTokenId?, abilityId?, itemId?, adHoc?: { ability, dc, onFail, onSuccess }, targetTokenIds: [ID] (1..=20), visibility? })` → `SaveAction { id, saves, offers }` | the caster's controller; a GM for `adHoc` or no caster | `TABLE_RUNNING` (R0) | one transaction; up to 8 targets < 1 s (SC-006); visibility defaults to the cause's (FR-014); writes `SAVE_MADE` per save and `OFFER_CHANGED` per offer; starts an active effect when the entry has a duration, concentration or repeat |
| `rollSave(saveId)` | the target's controller, or a GM | `TABLE_RUNNING` | only `awaiting_roll`; server rolls |
| `answerSaveModifier(saveId, modifier: Int)` | a GM | `TABLE_RUNNING` | only `needs_modifier` |
| `endActiveEffect(effectId)` | the caster's controller or a GM | `TABLE_RUNNING` | `ended_reason = by_person` |
| `resolveOffer(offerId, take)` | existing | existing (`TABLE_RUNNING`) | handles the new kinds (data-model) |
| `makeAttack(input)` | existing | existing | input gains `declaredWithinFeet: Boolean` (R11); conditions applied server-side (R3) |
| `applyActorCondition(actorId, conditionId, level?)` | existing (GM) | existing | `level` for levelled conditions; source `manual` |
| `clearActorCondition(actorId, conditionId)` | existing | existing | removes the `manual` source only; effect-held sources stay (edge case) |
| `updateWorldPlayersRollSaves(worldId, enabled)` | GM | `NOT_EXPOSED` R7 | as `updateWorldAutoApplyNpcDamage` |
| `updateWorldCriticalDamage(worldId, mode: CriticalDamage)` (`ROLL_DICE_TWICE`\|`DOUBLE_TOTAL`\|null = the system's default) | GM | `NOT_EXPOSED` R7 (world setup switch; Constitution VIII 1.10.0) | refused with `NO_CRITICALS` when the world's system declares none; `World.criticalDamage` answers the effective mode and whether it is the default |
| `setAbilityRules(abilityId, rules: JSON)` / `setItemRules(itemId, rules: JSON)` | who may edit the entry | `items:write` | validated against `RulesBlock` and the system's manifest; answers the entry with its new `rulesStatus` |
| `setAbilityEffectDamageType(effectId, damageType)` / `setItemEffectDamageType` | as above | `items:write` | type must be declared |
| `setRulesMark(worldId, entryKind, entryId, note?)` / `clearRulesMark(...)` | GM | `items:write` | emits `RULES_MARK_CHANGED`; never raises a status (FR-032) |

## Errors (fixed codes)

`SAVE_NOT_DECLARED`, `TARGET_LIMIT`, `SAVE_NOT_AWAITING`, `NOT_TARGET_CONTROLLER`,
`UNKNOWN_DAMAGE_TYPE`, `RULES_INVALID` (with the validation path),
`EFFECT_ALREADY_ENDED`, `NO_CRITICALS`.

## Events

| Code | Name | Payload |
|---|---|---|
| 50 | `save_made` | `{"saveId"}` |
| 51 | `effect_changed` | `{"effectId"}` |
| 52 | `rules_mark_changed` | `{"entryKind","entryId"}` |

TS mirrors beside `ATTACK_MADE_EVENT_CODE` in
`apps/web/src/engine/world/sync/playPanels.ts`.

## UI paths (Constitution VIII, both directions)

| Capability | App | Assistant |
|---|---|---|
| See an entry's status and unexpressed parts | badge + panel on ability/item/compendium/condition views and in the attack/save flow | `rulesStatus` field |
| Coverage | `RulesCoveragePage` (world → Rules) | `worldRulesCoverage` |
| Edit an entry's save/rules and damage types | ability/item editors' Rules section | `setAbilityRules`, `setItemRules`, `set*EffectDamageType` |
| Mark "needs a ruling" | status panel's "Needs a ruling" | `setRulesMark` / `clearRulesMark` |
| Creature resistances | 5e sheet's defences (existing) | `updateActorSystemData` (existing) |
| Call, roll, answer saves; end effects; take offers | PlayDock save flow, offer prompt | none: `TABLE_RUNNING` (ADR-051; Constitution VIII 1.10.0, running the table) |
| Players roll their own saves | Campaign settings | none: `NOT_EXPOSED` R7 (world setup switch, VIII 1.10.0) |
| Critical damage mode | Campaign settings | read `World.criticalDamage`; write none: `NOT_EXPOSED` R7 (world setup switch, VIII 1.10.0) |
| A creature's widened critical range | 5e sheet (`trait_data.critical_range`) | `updateActorSystemData` (existing) |
| An ability's or item's widened critical range | ability/item editors' Rules section | `setAbilityRules`, `setItemRules` |
