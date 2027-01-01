import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import {
  getActorsOfLoreEntry,
  type AffiliationKind,
  type LoreEntryActor,
} from "@/api/actorsGallery";
import { Card } from "@thunderforge/ui/card/Card.tsx";

const PANELS: Record<
  AffiliationKind,
  { title: string; none: string; testId: string }
> = {
  HOME: {
    title: "Who lives here",
    none: "Nobody you know of calls this place home.",
    testId: "lore-residents",
  },
  FACTION: {
    title: "Members",
    none: "It has no members you know of.",
    testId: "lore-members",
  },
};

/**
 * Spec 132 US7: the characters and NPCs whose home town or faction is this
 * entry, as far as the reader may see. An entry whose kind was changed keeps
 * the ones it had, so what is shown follows the actors, not only the kind.
 */
export function LoreMembersPanel({
  worldId,
  loreEntryId,
  entryKind,
}: {
  worldId: string;
  loreEntryId: string;
  entryKind: string | null | undefined;
}) {
  const [actors, setActors] = useState<LoreEntryActor[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    getActorsOfLoreEntry(loreEntryId)
      .then((read) => {
        if (!live) return;
        setActors(read);
        setFailed(false);
      })
      .catch(() => live && setFailed(true));
    return () => {
      live = false;
    };
  }, [loreEntryId, attempt]);
  const retry = useCallback(() => setAttempt((n) => n + 1), []);

  const own: AffiliationKind | null =
    entryKind === "location"
      ? "HOME"
      : entryKind === "faction"
        ? "FACTION"
        : null;
  if (failed) {
    return own ? (
      <Card className="grid gap-3 p-4">
        <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
          {PANELS[own].title}
        </h2>
        <p role="alert" className="text-sm text-muted-foreground">
          This list couldn&apos;t be read.{" "}
          <button
            type="button"
            className="text-primary hover:underline"
            onClick={retry}
          >
            Try again
          </button>
        </p>
      </Card>
    ) : null;
  }
  if (!actors) return null;
  return (["HOME", "FACTION"] as const).map((kind) => {
    const here = actors.filter((actor) => actor.kind === kind);
    if (here.length === 0 && kind !== own) return null;
    const { title, none, testId } = PANELS[kind];
    return (
      <Card key={kind} className="grid gap-3 p-4" data-testid={testId}>
        <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
          {title}
        </h2>
        {here.length === 0 ? (
          <p className="text-sm text-muted-foreground">{none}</p>
        ) : (
          <ul className="grid gap-2">
            {here.map((actor) => (
              <li
                key={actor.actorId}
                className="flex flex-wrap items-baseline justify-between gap-x-3"
              >
                <Link
                  to={`/world/${worldId}/actor/${actor.actorId}/view`}
                  className="min-w-0 text-sm wrap-anywhere text-primary hover:underline"
                >
                  {actor.label}
                </Link>
                <span className="text-xs text-muted-foreground">
                  {actor.isNpc ? "NPC" : "Player character"}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Card>
    );
  });
}
