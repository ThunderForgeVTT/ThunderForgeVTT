import { useMemo } from "react";
import { LoreThumb } from "@/pages/world/lore/LoreCover";
import { Link, useSearchParams } from "react-router-dom";
import { Badge } from "@thunderforge/ui/badge.tsx";
import { FantasyIcon } from "@thunderforge/ui/fantasy-icon/FantasyIcon.tsx";
import { cn } from "@/lib/utils";
import type { LoreEntryRecord } from "@/types/lore";
import {
  allTagsOf,
  buildLoreTree,
  filterLoreEntries,
  type LoreTreeNode,
} from "./loreTree";

/** How many entries "Recently changed" lists. */
export const RECENT_LORE = 8;

export interface LoreBrowserProps {
  worldId: string;
  /** The entries this reader may see, the compendium overview left out. */
  entries: readonly LoreEntryRecord[];
}

function readSet(raw: string | null): Set<string> {
  return new Set((raw ?? "").split(",").filter(Boolean));
}

/**
 * Spec 105 (FR-007): browsing a world's lore. The tree the Game Master filed
 * it in, narrowed by a tag, and what changed lately.
 *
 * Which branches are open, and the tag, live in the address (`?open=`,
 * `?tag=`), so Back and a shared link return to the same view.
 */
export function LoreBrowser({ worldId, entries }: LoreBrowserProps) {
  const [params, setParams] = useSearchParams();
  const open = useMemo(() => readSet(params.get("open")), [params]);
  const tag = params.get("tag");

  const tags = useMemo(() => allTagsOf(entries), [entries]);
  const shown = useMemo(
    () => (tag ? filterLoreEntries(entries, `#${tag}`) : [...entries]),
    [entries, tag],
  );
  const roots = useMemo(() => buildLoreTree(shown), [shown]);
  const recent = useMemo(
    () =>
      [...entries]
        .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
        .slice(0, RECENT_LORE),
    [entries],
  );

  const update = (change: (next: URLSearchParams) => void) => {
    const next = new URLSearchParams(params);
    change(next);
    setParams(next, { replace: true, preventScrollReset: true });
  };

  const toggle = (id: string) =>
    update((next) => {
      const ids = readSet(next.get("open"));
      if (ids.has(id)) ids.delete(id);
      else ids.add(id);
      if (ids.size === 0) next.delete("open");
      else next.set("open", [...ids].join(","));
    });

  const chooseTag = (value: string | null) =>
    update((next) => {
      if (value) next.set("tag", value);
      else next.delete("tag");
    });

  // With a tag chosen every branch leading to a match is open, or the
  // matches would be filtered in and then hidden in closed branches.
  const isOpen = (id: string) => !!tag || open.has(id);

  const entryLink = (entry: LoreEntryRecord) => (
    <Link
      to={`/world/${worldId}/lore/${entry.id}/view`}
      className="min-w-0 rounded-sm break-words hover:underline focus-visible:outline-2 focus-visible:outline-ring"
    >
      {entry.title}
    </Link>
  );

  const hiddenBadge = (entry: LoreEntryRecord) =>
    entry.hidden ? (
      <Badge variant="outline" className="shrink-0">
        Hidden
      </Badge>
    ) : null;

  const renderNode = (node: LoreTreeNode<LoreEntryRecord>) => {
    const hasChildren = node.children.length > 0;
    const expanded = hasChildren && isOpen(node.entry.id);
    return (
      <li key={node.entry.id} className="grid gap-1">
        <div
          className="flex min-w-0 items-center gap-2"
          data-testid={`lore-tree-node-${node.entry.id}`}
        >
          {hasChildren ? (
            <button
              type="button"
              onClick={() => toggle(node.entry.id)}
              aria-expanded={expanded}
              aria-label={`${expanded ? "Close" : "Open"} ${node.entry.title}`}
              className="grid size-6 shrink-0 place-items-center rounded-sm text-muted-foreground hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring"
            >
              <FantasyIcon
                name="arrow-left"
                size={14}
                className={cn(
                  "transition-transform",
                  expanded ? "-rotate-90" : "rotate-180",
                )}
              />
            </button>
          ) : (
            <span aria-hidden="true" className="size-6 shrink-0" />
          )}
          <LoreThumb cover={node.entry.cover} className="size-6" />
          {entryLink(node.entry)}
          {hiddenBadge(node.entry)}
          {hasChildren ? (
            <span className="shrink-0 text-xs text-muted-foreground">
              {node.children.length}
            </span>
          ) : null}
        </div>
        {expanded ? (
          <ul className="ml-3 grid gap-1 border-l border-border pl-3">
            {node.children.map(renderNode)}
          </ul>
        ) : null}
      </li>
    );
  };

  return (
    <div className="grid gap-8 lg:grid-cols-[minmax(0,1fr)_minmax(0,18rem)]">
      <section aria-labelledby="lore-browse-heading" className="grid gap-4">
        <h3 id="lore-browse-heading" className="text-lg font-semibold">
          Browse
        </h3>
        {tags.length > 0 ? (
          <div
            className="flex flex-wrap gap-2"
            role="group"
            aria-label="Filter by tag"
            data-testid="lore-tag-filter"
          >
            {tags.map((value) => {
              const chosen = value === tag;
              return (
                <button
                  key={value}
                  type="button"
                  aria-pressed={chosen}
                  onClick={() => chooseTag(chosen ? null : value)}
                  className={cn(
                    "rounded-full border px-3 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring",
                    chosen
                      ? "border-primary bg-primary/10 text-primary"
                      : "border-border text-muted-foreground hover:bg-muted hover:text-foreground",
                  )}
                >
                  #{value}
                </button>
              );
            })}
          </div>
        ) : null}
        {roots.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {tag
              ? `Nothing is tagged #${tag}.`
              : "No lore has been written yet."}
          </p>
        ) : (
          <ul className="grid gap-1" data-testid="lore-destination-tree">
            {roots.map(renderNode)}
          </ul>
        )}
      </section>
      {recent.length > 0 ? (
        <section
          aria-labelledby="lore-recent-heading"
          className="grid content-start gap-3"
          data-testid="lore-recent"
        >
          <h3 id="lore-recent-heading" className="text-lg font-semibold">
            Recently changed
          </h3>
          <ol className="grid gap-2">
            {recent.map((entry) => (
              <li key={entry.id} className="flex min-w-0 items-center gap-2">
                <LoreThumb cover={entry.cover} />
                {entryLink(entry)}
                {hiddenBadge(entry)}
              </li>
            ))}
          </ol>
        </section>
      ) : null}
    </div>
  );
}
