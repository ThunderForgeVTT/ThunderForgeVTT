import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import {
  getLoreAutoLinks,
  getLoreAutoLink,
  setLoreAutoLink,
  undoLoreAutoLink,
  type LoreAutoLinkRecord,
} from "@/api/loreLinking";

/** "Linked 3 names", or nothing when the save linked none (FR-006). */
export function linkedNamesNote(links: LoreAutoLinkRecord[]): string | null {
  const made = links.filter((l) => l.madeInCurrentRevision).length;
  if (made === 0) return null;
  return made === 1 ? "Linked 1 name." : `Linked ${made} names.`;
}

/**
 * Spec 113 (FR-005, FR-006): the links saves made in this entry, each with
 * an undo. Undoing keeps the words and never makes that link again.
 */
export function LoreAutoLinks({
  loreEntryId,
  revisionId,
  onUndone,
}: {
  loreEntryId: string;
  /** The entry's current revision: the list is asked again when it moves. */
  revisionId: string | null;
  onUndone: (entry: {
    content: string;
    currentRevisionId: string | null;
  }) => void;
}) {
  const [links, setLinks] = useState<LoreAutoLinkRecord[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    getLoreAutoLinks(loreEntryId)
      .then((found) => live && setLinks(found))
      .catch(() => live && setLinks([]));
    return () => {
      live = false;
    };
  }, [loreEntryId, revisionId]);

  if (links.length === 0) return null;
  const undo = async (link: LoreAutoLinkRecord) => {
    try {
      const saved = await undoLoreAutoLink({
        loreEntryId,
        targetEntryId: link.target.id,
        expectedCurrentRevisionId: revisionId,
      });
      setError(null);
      onUndone(saved);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not undo that link.");
    }
  };
  return (
    <Card className="grid gap-3 p-4" data-testid="lore-auto-links">
      <div>
        <h2 className="font-semibold">Linked for you</h2>
        <p className="text-sm text-muted-foreground">
          Names linked when this entry was saved. Undo one to keep the words
          without the link; it will not be linked again.
        </p>
      </div>
      <ul className="flex flex-wrap gap-2">
        {links.map((link) => (
          <li
            key={link.target.id}
            className="flex items-center gap-2 rounded-full border border-dashed px-3 py-0.5 text-sm"
            data-testid="lore-auto-link"
          >
            <span>
              {link.words}
              {link.words.toLowerCase() !== link.target.title.toLowerCase() ? (
                <span className="text-muted-foreground">
                  {" "}
                  → {link.target.title}
                </span>
              ) : null}
            </span>
            <button
              type="button"
              className="text-muted-foreground underline hover:text-foreground"
              aria-label={`Undo the link on ${link.words}`}
              onClick={() => void undo(link)}
            >
              Undo
            </button>
          </li>
        ))}
      </ul>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </Card>
  );
}

/**
 * Spec 113 (FR-001): whoever runs the world turns linking as you write on
 * or off. It never rewrites what is already saved.
 */
export function LoreAutoLinkSwitch({ worldId }: { worldId: string }) {
  const [on, setOn] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    getLoreAutoLink(worldId)
      .then((value) => live && setOn(value))
      .catch(() => live && setOn(null));
    return () => {
      live = false;
    };
  }, [worldId]);
  if (on === null) return null;
  return (
    <div
      className="flex flex-wrap items-center justify-between gap-3"
      data-testid="lore-auto-link-switch"
    >
      <p className="text-sm">
        <span className="font-medium">Link names as you write: </span>
        {on ? "on" : "off"}.{" "}
        <span className="text-muted-foreground">
          Each save links the first mention of other entries&apos; names.
        </span>
      </p>
      <Button
        variant="secondary"
        size="sm"
        disabled={busy}
        aria-pressed={on}
        onClick={async () => {
          setBusy(true);
          try {
            setOn(await setLoreAutoLink(worldId, !on));
          } finally {
            setBusy(false);
          }
        }}
      >
        {on ? "Turn off" : "Turn on"}
      </Button>
    </div>
  );
}
