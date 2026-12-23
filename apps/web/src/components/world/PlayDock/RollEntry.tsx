import { useState } from "react";

import { revealRoll } from "@/api/roll";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import type {
  DieOutcomeRecord,
  WorldRollEntry,
  WorldRollRecord,
} from "@/types/roll";

import type { WorldSystemCondition } from "@/api/actorConditions";
import { ConditionReminders } from "@/components/rules/ConditionReminders";
import { describeRulesFacet } from "@/components/rules/facetLabels";
import { feedTime } from "./feedTime";
import { RerollButtons } from "./RerollButtons";

export interface RollEntryProps {
  worldId: string;
  entry: WorldRollEntry;
  isGm: boolean;
  /** Takes the revealed roll in at once, ahead of its event. */
  onRevealed: (roll: WorldRollRecord) => void;
  /** Takes a reroll in at once, ahead of its event. */
  onRerolled?: (roll: WorldRollRecord) => void;
  /**
   * Spec 126: the conditions the world's system declares, for naming the
   * ones that shaped this roll and showing what they leave to the table.
   */
  conditions?: WorldSystemCondition[];
}

const BADGE =
  "rounded bg-muted px-1.5 py-0.5 text-[0.65rem] font-semibold tracking-widest text-muted-foreground uppercase";

const VISIBILITY_BADGE = {
  EVERYONE: null,
  GM_EYES: "GM's eyes",
  GM_ONLY: "GM only",
} as const;

function total(roll: WorldRollRecord): string {
  const { resultKind, resultValue } = roll.resolution;
  return resultKind === "SUCCESS_COUNT"
    ? `${resultValue} ${resultValue === 1 ? "success" : "successes"}`
    : String(resultValue);
}

/**
 * Spec 084 FR-016: the values a die rolled and did not use, in order. A
 * reroll replaces the value before it (a chain stored before spec 083 has no
 * steps, and every extra value in it was a reroll); an explosion adds to it,
 * so it strikes nothing. A last value the die did not end on, such as a 1
 * that Great Weapon Fighting reads as a 3, is struck too.
 */
function struckRolls(die: DieOutcomeRecord): number[] {
  const steps = die.steps ?? [];
  const struck = die.rolls
    .slice(0, -1)
    .filter((_, at) => (steps[at] ?? "REROLL") === "REROLL");
  const last = die.rolls[die.rolls.length - 1];
  if (
    // Only a chain of rerolls ends on its own last value: one that explodes,
    // penetrates or implodes comes to its sum (spec 128).
    steps.every((step) => step === "REROLL") &&
    last !== undefined &&
    last !== die.finalValue
  ) {
    struck.push(last);
  }
  return struck;
}

/**
 * Spec 081: one roll in the chat feed, exactly as the server answered it for
 * this viewer. A `MaskedRoll` has no dice to show, so `****` is all there is;
 * the marks and the Reveal button read the entry's own visibility.
 */
export function RollEntry({
  worldId,
  entry,
  isGm,
  onRevealed,
  onRerolled = onRevealed,
  conditions = [],
}: RollEntryProps) {
  const conditionLabel = (id: string) =>
    conditions.find((condition) => condition.id === id)?.label;
  const [revealing, setRevealing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const time = (
    <time className="ml-auto text-xs text-muted-foreground">
      {feedTime(entry.createdAt)}
    </time>
  );

  if (entry.__typename === "MaskedRoll") {
    return (
      <div
        data-testid="roll-entry"
        data-roll-id={entry.id}
        data-masked="true"
        className="flex items-baseline gap-2"
      >
        <span className="text-sm">
          <span className="font-semibold">{entry.rollerName}</span> rolled for
          the GM:{" "}
          <span data-testid="roll-total" className="font-mono">
            ****
          </span>
        </span>
        {time}
      </div>
    );
  }

  // The conditions named by this roll's facets (`condition:<id>:<effect>`).
  const inPlay = entry.facets
    .map((facet) => /^condition:([^:]+):/.exec(facet.id)?.[1])
    .filter((id): id is string => id !== undefined);
  const badge = VISIBILITY_BADGE[entry.visibility];
  const mayReveal = isGm && badge !== null && entry.revealedAt === null;

  const handleReveal = async () => {
    setRevealing(true);
    setError(null);
    try {
      onRevealed(await revealRoll(worldId, entry.id));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to reveal");
    } finally {
      setRevealing(false);
    }
  };

  return (
    <div
      data-testid="roll-entry"
      data-roll-id={entry.id}
      data-visibility={entry.visibility}
      data-rerolled={entry.rerolledBy !== null ? "true" : undefined}
    >
      <div className="flex items-baseline gap-2">
        <span className="text-sm font-semibold">{entry.rollerName}</span>
        {badge && entry.revealedAt === null ? (
          <span className={BADGE} data-testid="roll-visibility">
            {badge}
          </span>
        ) : null}
        {entry.source === "DISCORD" ? (
          <span className={BADGE} data-testid="roll-source">
            from Discord
          </span>
        ) : null}
        {entry.facets.map((facet) => (
          <span
            key={facet.id}
            className={BADGE}
            data-testid="roll-facet"
            data-facet-id={facet.id}
          >
            {facet.label !== facet.id
              ? facet.label
              : (describeRulesFacet(facet.id, conditionLabel) ?? facet.label)}
          </span>
        ))}
        {time}
      </div>
      <p
        className={
          entry.rerolledBy !== null
            ? "text-sm line-through opacity-60"
            : "text-sm"
        }
        data-testid={entry.rerolledBy !== null ? "roll-rerolled" : undefined}
      >
        {entry.label ? (
          <span data-testid="roll-label" className="font-medium">
            {entry.label}:{" "}
          </span>
        ) : null}
        <span className="font-mono text-muted-foreground">{entry.formula}</span>{" "}
        <span className="text-muted-foreground" data-testid="roll-dice">
          [
          {entry.resolution.dice.map((die, at) => (
            <span key={at}>
              {at > 0 ? ", " : null}
              {struckRolls(die).map((value, step) => (
                <span
                  key={step}
                  className="mr-1 line-through opacity-60"
                  data-testid="roll-die-struck"
                >
                  {value}
                </span>
              ))}
              {/* A die the formula dropped, such as the low one of 2d20kh1. */}
              <span className={die.kept ? undefined : "line-through"}>
                {die.finalValue}
              </span>
            </span>
          ))}
          ]
        </span>{" "}
        = <strong data-testid="roll-total">{total(entry)}</strong>
      </p>
      <ConditionReminders declared={conditions} held={inPlay} />
      {entry.spent !== null ? (
        <p className="text-xs text-muted-foreground" data-testid="roll-spent">
          Rerolled with {entry.spent.label}
        </p>
      ) : null}
      {entry.revealedAt !== null ? (
        <p
          className="text-xs text-muted-foreground"
          data-testid="roll-revealed"
        >
          revealed by {entry.revealedByName ?? "the GM"}
        </p>
      ) : null}
      <RerollButtons worldId={worldId} roll={entry} onRerolled={onRerolled} />
      {mayReveal ? (
        <Button
          type="button"
          size="sm"
          variant="secondary"
          className="mt-1"
          disabled={revealing}
          onClick={() => void handleReveal()}
          data-testid="roll-reveal-button"
        >
          {revealing ? "Revealing…" : "Reveal"}
        </Button>
      ) : null}
      {error ? <p className="text-sm text-destructive">{error}</p> : null}
    </div>
  );
}
