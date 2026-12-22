/**
 * Spec 126 T031: what a rules facet on a roll says to the table.
 *
 * The server records why a roll changed as facet ids: a condition's effect
 * (`condition:<id>:<effect>`, and on an attack roll
 * `condition:<id>:<effect>:<attacker|target>` for whose condition it is), a
 * critical's reason (`critical:natural:<face>`,
 * `critical:range:<from>:<source>`) and the critical damage mode
 * (`critical_damage:<mode>`). Condition names come from the world's system
 * (`labelOf`); none is written here.
 */

const EFFECT_WORDS: Record<string, string> = {
  advantage: "advantage",
  disadvantage: "disadvantage",
  crit_on_hit: "critical",
  auto_fail: "automatic failure",
  penalty: "penalty",
};

const DAMAGE_WORDS: Record<string, string> = {
  roll_dice_twice: "dice rolled twice",
  double_total: "doubled total",
};

const SIDES = new Set(["attacker", "target"]);

const RANGE_SOURCES: Record<string, string> = {
  ability: "the ability",
  item: "the item",
};

/** The text for a rules facet, or null when `id` is not one. */
export function describeRulesFacet(
  id: string,
  labelOf: (conditionId: string) => string | undefined = () => undefined,
): string | null {
  const parts = id.split(":");
  if (parts[0] === "condition" && (parts.length === 3 || parts.length === 4)) {
    const [, conditionId, effect, side] = parts;
    const word = EFFECT_WORDS[effect];
    if (!word) return null;
    const name = (
      labelOf(conditionId) ?? conditionId.replace(/_/g, " ")
    ).toLowerCase();
    if (side === undefined) return `${word}: ${name}`;
    if (!SIDES.has(side)) return null;
    // "advantage: target is prone"; a penalty is a quantity, not a state.
    return effect === "penalty"
      ? `${word}: ${side}'s ${name}`
      : `${word}: ${side} is ${name}`;
  }
  if (parts[0] === "critical" && parts[1] === "natural" && parts.length === 3) {
    return `critical: natural ${parts[2]}`;
  }
  if (parts[0] === "critical" && parts[1] === "range" && parts.length === 4) {
    const [, , from, source] = parts;
    const by = RANGE_SOURCES[source];
    return `critical: natural ${from} (range ${from}–20${by ? `, from ${by}` : ""})`;
  }
  if (parts[0] === "critical_damage" && parts.length === 2) {
    const word = DAMAGE_WORDS[parts[1]];
    return word ? `critical damage: ${word}` : null;
  }
  return null;
}
