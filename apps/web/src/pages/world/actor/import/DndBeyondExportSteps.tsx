/**
 * Spec 120 FR-032 (owner, 2026-12-19): D&D Beyond serves a character's
 * sheet PDF only after someone has made it, from the character's page. Until
 * then the address our import reads answers "not found". These are the
 * steps, in words: their interface is theirs, so no screenshot of it.
 *
 * The download uses the importing person's own D&D Beyond username, so a
 * Game Master bringing in a player's character reaches it through their own
 * campaign; the sentence for that case says so.
 */
export const EXPORT_STEPS = [
  "Open the character on D&D Beyond and select the anvil icon.",
  "Choose What's Next.",
  "Choose Export as PDF.",
] as const;

export function DndBeyondExportSteps({
  className = "",
  where = "here",
}: {
  className?: string;
  /** Where the link is pasted: here, or (on Connections) a character's import. */
  where?: "here" | "import";
}) {
  return (
    <div
      className={`grid min-w-0 gap-1.5 text-sm text-muted-foreground ${className}`}
      data-testid="dndbeyond-export-steps"
    >
      <p>
        D&amp;D Beyond makes a sheet&apos;s PDF only when asked. Before the
        first download:
      </p>
      <ol className="ml-5 list-decimal space-y-0.5">
        {EXPORT_STEPS.map((step) => (
          <li key={step}>{step}</li>
        ))}
        <li>
          {where === "here"
            ? "Paste the character's link here."
            : "Paste the character's link into its import in ThunderForge."}
        </li>
      </ol>
      <p>
        The download uses your D&amp;D Beyond username. As Game Master, you can
        bring in a player&apos;s character from your D&amp;D Beyond campaign
        once its PDF has been exported.
      </p>
    </div>
  );
}
