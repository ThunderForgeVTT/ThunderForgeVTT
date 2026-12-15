import { useEffect, useMemo, useState } from "react";
import { LoreThumb } from "@/pages/world/lore/LoreCover";
import { Link } from "react-router-dom";
import { getWorldLoreEntries } from "@/api/lore";
import { COMPENDIUM_OVERVIEW_SLUG } from "@/api/compendiumOverview";
import { Badge } from "@thunderforge/ui/badge.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import type { LoreEntryRecord } from "@/types/lore";

/** How many entries the home shows before "All lore". */
export const LORE_PREVIEW_COUNT = 6;

/**
 * Spec 105 (FR-010): the home's lore section, a preview of the lore's own
 * page: the entries changed most recently, how many there are, and the way
 * to all of them. What it lists is what the server shows this reader.
 */
export function LorePreview({ worldId }: { worldId: string }) {
  const [entries, setEntries] = useState<LoreEntryRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useResetOnChange(worldId, () => {
    setEntries(null);
    setError(null);
  });

  useEffect(() => {
    let active = true;
    getWorldLoreEntries(worldId)
      .then((result) => {
        if (active) setEntries(result);
      })
      .catch((err: unknown) => {
        if (active) setError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      active = false;
    };
  }, [worldId]);

  const lore = useMemo(
    () =>
      (entries ?? [])
        .filter((entry) => entry.slug !== COMPENDIUM_OVERVIEW_SLUG)
        .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
    [entries],
  );
  // Spec 105 (T049): what the Game Master has not shown yet. Only someone
  // who may see a hidden entry ever receives one, so players never get this.
  const drafts = useMemo(() => lore.filter((entry) => entry.hidden), [lore]);

  if (error) {
    return (
      <p className="text-sm text-destructive">Failed to load lore: {error}</p>
    );
  }
  if (entries === null) {
    return <p className="text-sm text-muted-foreground">Loading lore…</p>;
  }

  return (
    <div className="grid gap-3" data-testid="lore-preview">
      {lore.length === 0 ? (
        <p className="text-sm text-muted-foreground">No lore entries yet.</p>
      ) : (
        <ul className="grid grid-cols-[minmax(0,1fr)] gap-2 sm:grid-cols-[repeat(2,minmax(0,1fr))]">
          {lore.slice(0, LORE_PREVIEW_COUNT).map((entry) => (
            <li key={entry.id} className="min-w-0">
              <Link
                to={`/world/${worldId}/lore/${entry.id}/view`}
                className="flex min-w-0 items-center gap-2 rounded-lg border border-border p-3 transition-colors hover:bg-muted/40 focus-visible:outline-2 focus-visible:outline-ring"
                data-testid={`lore-preview-entry-${entry.id}`}
              >
                <LoreThumb cover={entry.cover} size="md" />
                <span className="min-w-0 font-medium [overflow-wrap:anywhere]">
                  {entry.title}
                </span>
                {entry.hidden ? (
                  <Badge variant="outline" className="shrink-0">
                    Hidden
                  </Badge>
                ) : null}
              </Link>
            </li>
          ))}
        </ul>
      )}
      {drafts.length > 0 ? (
        <div className="grid gap-1" data-testid="lore-preview-drafts">
          <h4 className="text-sm font-semibold">
            Drafts{" "}
            <span className="font-normal text-muted-foreground">
              ({drafts.length} hidden from players)
            </span>
          </h4>
          <ul className="flex flex-wrap gap-x-3 gap-y-1 text-sm">
            {drafts.slice(0, LORE_PREVIEW_COUNT).map((entry) => (
              <li key={entry.id} className="min-w-0">
                <Link
                  to={`/world/${worldId}/lore/${entry.id}/view`}
                  className="underline-offset-2 hover:underline"
                >
                  {entry.title}
                </Link>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <Button
        asChild
        variant="secondary"
        icon="quill"
        className="justify-self-start"
        data-testid="lore-preview-all"
      >
        <Link to={`/world/${worldId}/lore`}>
          {lore.length > 0 ? `All lore (${lore.length})` : "Open the lore"}
        </Link>
      </Button>
    </div>
  );
}
