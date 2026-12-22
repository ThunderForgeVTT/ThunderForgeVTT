import type { ActorSheetCondition } from "@thunderforge/host";

import { cardClass, hintClass, sectionHeadingClass } from "../components/styles";

/**
 * Spec 126 T034: the conditions this character holds, with a level where the
 * condition has levels and what it holds by when another condition implies
 * it. The host hands them in (`ActorSheetProps.conditions`); the sheet
 * fetches nothing. Applying or lifting one is the Game Master's, on the
 * board, so nothing here is a control.
 */
export default function HeldConditions({
  conditions = [],
}: {
  conditions?: ActorSheetCondition[];
}) {
  if (conditions.length === 0) return null;
  return (
    <section
      aria-labelledby="dnd5e-held-conditions-heading"
      className={`${cardClass} grid gap-2 @md:col-span-2 @xl:col-span-3 @7xl:col-span-4`}
      data-testid="dnd5e-held-conditions"
    >
      <h2 id="dnd5e-held-conditions-heading" className={sectionHeadingClass}>
        Conditions
      </h2>
      <ul className="flex flex-wrap gap-2">
        {conditions.map((condition) => (
          <li
            key={condition.id}
            data-condition={condition.id}
            data-level={condition.level ?? undefined}
            className="rounded-lg border border-border px-2 py-1 text-sm"
          >
            <span className="font-medium">{condition.name}</span>
            {condition.level !== null ? (
              <span className={hintClass}> · level {condition.level}</span>
            ) : null}
            {condition.impliedBy.length > 0 ? (
              <span className={hintClass}>
                {" "}
                · from {condition.impliedBy.join(", ")}
              </span>
            ) : null}
          </li>
        ))}
      </ul>
    </section>
  );
}
