import { useEffect, useState } from "react";
import { LoreThumb } from "@/pages/world/lore/LoreCover";
import { Link } from "react-router-dom";
import { searchLore } from "@/api/lore";
import { Badge } from "@thunderforge/ui/badge.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import type { LoreSearchHitRecord } from "@/types/lore";

/** How long typing must pause before the search is asked. */
export const LORE_SEARCH_DEBOUNCE_MS = 250;

export interface LoreSearchProps {
  worldId: string;
  query: string;
  onQueryChange: (query: string) => void;
}

type Answer =
  | { query: string; hits: LoreSearchHitRecord[] }
  | { query: string; error: string };

/**
 * Spec 105 (FR-008): searching a world's lore by title and by what the
 * entries say. The server decides what this reader may find; a hidden entry
 * is never a hit for a player, and none of its words reach an excerpt.
 */
export function LoreSearch({ worldId, query, onQueryChange }: LoreSearchProps) {
  const [answer, setAnswer] = useState<Answer | null>(null);
  const trimmed = query.trim();

  useEffect(() => {
    if (!trimmed) return;
    let active = true;
    const timer = window.setTimeout(() => {
      searchLore(worldId, trimmed)
        .then((hits) => {
          if (active) setAnswer({ query: trimmed, hits });
        })
        .catch((error: unknown) => {
          if (active) {
            setAnswer({
              query: trimmed,
              error: error instanceof Error ? error.message : String(error),
            });
          }
        });
    }, LORE_SEARCH_DEBOUNCE_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [worldId, trimmed]);

  const current = answer && answer.query === trimmed ? answer : null;

  return (
    <div className="grid gap-3" data-testid="lore-search">
      <Input
        type="search"
        placeholder="Search lore by title or text…"
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        aria-label="Search lore"
        data-testid="lore-search-input"
      />
      {!trimmed ? null : !current ? (
        <p className="text-sm text-muted-foreground" aria-live="polite">
          Searching…
        </p>
      ) : "error" in current ? (
        <p className="text-sm text-destructive" role="alert">
          The search failed: {current.error}
        </p>
      ) : current.hits.length === 0 ? (
        <p className="text-sm text-muted-foreground" aria-live="polite">
          Nothing in this world's lore mentions “{trimmed}”.
        </p>
      ) : (
        <ol
          className="grid gap-2"
          aria-label={`${current.hits.length} results`}
          data-testid="lore-search-results"
        >
          {current.hits.map(({ entry, excerpt }) => (
            <li key={entry.id}>
              <Link
                to={`/world/${worldId}/lore/${entry.id}/view`}
                className="grid gap-1 rounded-lg border border-border p-3 transition-colors hover:bg-muted/40 focus-visible:outline-2 focus-visible:outline-ring"
                data-testid={`lore-search-hit-${entry.id}`}
              >
                <span className="flex flex-wrap items-center gap-2 font-medium">
                  <LoreThumb cover={entry.cover} />
                  <span className="min-w-0 break-words">{entry.title}</span>
                  {entry.hidden ? (
                    <Badge variant="outline">Hidden from players</Badge>
                  ) : null}
                </span>
                {excerpt ? (
                  <span className="line-clamp-3 text-sm break-words text-muted-foreground">
                    {excerpt}
                  </span>
                ) : null}
              </Link>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}
