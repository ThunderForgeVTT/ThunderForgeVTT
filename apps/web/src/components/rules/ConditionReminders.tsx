import type { WorldSystemCondition } from "@/api/actorConditions";

/**
 * Spec 126 US1-6: the parts of a condition's rule the engine leaves to the
 * table, shown wherever a creature under it attacks, saves or moves. The
 * texts are the system's (`ruling` on its conditions); nothing here knows
 * what any condition is.
 */
export function ConditionReminders({
  declared,
  held,
}: {
  declared: WorldSystemCondition[];
  /** The condition ids in force on the creatures involved. */
  held: string[];
}) {
  const reminders = declared
    .filter((condition) => held.includes(condition.id))
    .flatMap((condition) =>
      (condition.ruling ?? []).map((item) => ({
        key: `${condition.id}:${item.id}`,
        label: condition.label,
        text: item.text,
      })),
    );
  if (reminders.length === 0) return null;
  return (
    <ul
      className="grid gap-0.5 text-muted-foreground"
      data-testid="condition-reminders"
      aria-label="Rules left to the table"
    >
      {reminders.map((reminder) => (
        <li key={reminder.key} data-testid="condition-reminder">
          <span className="font-semibold">{reminder.label}:</span>{" "}
          {reminder.text}
        </li>
      ))}
    </ul>
  );
}
