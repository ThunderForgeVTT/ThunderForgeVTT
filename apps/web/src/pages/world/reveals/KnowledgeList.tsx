import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { getActorKnowledge } from "@/api/reveals";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import type { KnowledgeRecord } from "@/types/reveals";

/**
 * Spec 105 (FR-021): who a character has met and what it knows, as the
 * Game Master showed it. What it alone was shown is marked "only you".
 */
export function KnowledgeList({
  worldId,
  actorId,
  actorLabel,
}: {
  worldId: string;
  actorId: string;
  actorLabel: string;
}) {
  const [knowledge, setKnowledge] = useState<KnowledgeRecord | null>(null);
  useResetOnChange(`${worldId}|${actorId}`, () => setKnowledge(null));
  useEffect(() => {
    let active = true;
    getActorKnowledge(worldId, actorId)
      .then((k) => active && setKnowledge(k))
      .catch(
        () => active && setKnowledge({ met: [], knows: [], secretIds: [] }),
      );
    return () => {
      active = false;
    };
  }, [worldId, actorId]);

  if (!knowledge) return null;
  const secret = new Set(knowledge.secretIds);
  const onlyYou = (id: string) =>
    secret.has(id) ? (
      <span className="ml-1.5 rounded border border-border px-1 text-xs text-muted-foreground">
        only you
      </span>
    ) : null;

  return (
    <div className="grid gap-4 sm:grid-cols-2" data-testid="player-knowledge">
      <Card className="grid content-start gap-2 p-4" data-testid="player-met">
        <h3 className="text-sm font-semibold">Who {actorLabel} has met</h3>
        {knowledge.met.length === 0 ? (
          <p className="text-sm text-muted-foreground italic">No one yet.</p>
        ) : (
          <ul className="grid gap-1 text-sm">
            {knowledge.met.map((actor) => (
              <li key={actor.id}>
                <Link
                  to={`/world/${worldId}/actor/${actor.id}/view`}
                  className="text-primary hover:underline"
                  data-testid={`player-met-${actor.id}`}
                >
                  {actor.label}
                </Link>
                {onlyYou(actor.id)}
              </li>
            ))}
          </ul>
        )}
      </Card>
      <Card className="grid content-start gap-2 p-4" data-testid="player-knows">
        <h3 className="text-sm font-semibold">What {actorLabel} knows</h3>
        {knowledge.knows.length === 0 ? (
          <p className="text-sm text-muted-foreground italic">
            Nothing shown yet.
          </p>
        ) : (
          <ul className="grid gap-1 text-sm">
            {knowledge.knows.map((entry) => (
              <li key={entry.id}>
                <Link
                  to={`/world/${worldId}/lore/${entry.id}/view`}
                  className="text-primary hover:underline"
                  data-testid={`player-knows-${entry.id}`}
                >
                  {entry.title}
                </Link>
                {onlyYou(entry.id)}
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
