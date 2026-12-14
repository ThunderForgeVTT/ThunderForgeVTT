import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import type { FantasyIconName } from "@thunderforge/ui/fantasy-icon/FantasyIcon.tsx";
import { useResetOnChange } from "@/hooks/useResetOnChange";

/** How many entries a home section shows before "All …". */
export const COMPENDIUM_PREVIEW_COUNT = 6;

export interface PreviewEntry {
  id: string;
  title: string;
  /** Where the entry opens; the destination itself when it has no page. */
  href: string;
}

/**
 * Spec 105 (FR-026, T070): a home section for one of the compendium's kinds
 * as a preview of its own page: the first few the reader may see, how many
 * there are, and the way to all of them. What `load` returns is the
 * server's answer for this reader, so a player never sees what is hidden.
 */
export function CompendiumPreview({
  worldId,
  kind,
  noun,
  icon,
  destination,
  load,
}: {
  worldId: string;
  /** The test-id stem: `${kind}-preview`. */
  kind: string;
  /** Plural, lower case: "NPCs", "items". */
  noun: string;
  icon: FantasyIconName;
  destination: string;
  load: (worldId: string) => Promise<PreviewEntry[]>;
}) {
  const [entries, setEntries] = useState<PreviewEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useResetOnChange(worldId, () => {
    setEntries(null);
    setError(null);
  });

  useEffect(() => {
    let active = true;
    load(worldId)
      .then((result) => {
        if (active) setEntries(result);
      })
      .catch((err: unknown) => {
        if (active) setError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      active = false;
    };
  }, [worldId, load]);

  if (error) {
    return (
      <p className="text-sm text-destructive">
        Failed to load {noun}: {error}
      </p>
    );
  }
  if (entries === null) {
    return <p className="text-sm text-muted-foreground">Loading {noun}…</p>;
  }

  return (
    <div className="grid gap-3" data-testid={`${kind}-preview`}>
      {entries.length === 0 ? (
        <p className="text-sm text-muted-foreground">No {noun} yet.</p>
      ) : (
        <ul className="grid grid-cols-[minmax(0,1fr)] gap-2 sm:grid-cols-[repeat(2,minmax(0,1fr))]">
          {entries.slice(0, COMPENDIUM_PREVIEW_COUNT).map((entry) => (
            <li key={entry.id} className="min-w-0">
              <Link
                to={entry.href}
                className="flex min-w-0 items-center gap-2 rounded-lg border border-border p-3 transition-colors hover:bg-muted/40 focus-visible:outline-2 focus-visible:outline-ring"
                data-testid={`${kind}-preview-entry-${entry.id}`}
              >
                <span className="min-w-0 font-medium [overflow-wrap:anywhere]">
                  {entry.title}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
      <Button
        asChild
        variant="secondary"
        icon={icon}
        className="justify-self-start"
        data-testid={`${kind}-preview-all`}
      >
        <Link to={destination}>
          {entries.length > 0
            ? `All ${noun} (${entries.length}) →`
            : `Open ${noun} →`}
        </Link>
      </Button>
    </div>
  );
}
