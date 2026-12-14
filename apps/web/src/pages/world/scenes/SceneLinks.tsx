import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { getSceneAppearing } from "@/api/scenes";
import type { Backlink } from "@/api/backlinks";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { LinkedFromPanel } from "@/pages/world/links/LinkedFromPanel";

/**
 * Spec 105 US5 (T066): a scene's place in the web of links. "Appearing"
 * lists the characters with a token here, and "Linked from" what is
 * written about the scene elsewhere. Both are the server's answer for this
 * reader: a player never sees a character hidden from them.
 */
export function SceneLinks({
  worldId,
  sceneId,
}: {
  worldId: string;
  sceneId: string;
}) {
  const [appearing, setAppearing] = useState<Backlink[] | null>(null);
  useResetOnChange(sceneId, () => setAppearing(null));
  useEffect(() => {
    let active = true;
    getSceneAppearing(sceneId)
      .then((result) => {
        if (active) setAppearing(result);
      })
      .catch(() => {
        if (active) setAppearing([]);
      });
    return () => {
      active = false;
    };
  }, [sceneId]);

  return (
    <div className="grid gap-4 md:grid-cols-2">
      <Card
        className="grid content-start gap-2 p-4"
        data-testid="scene-appearing"
      >
        <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
          Appearing
        </h2>
        {appearing === null ? (
          <p className="text-sm text-muted-foreground">Loading…</p>
        ) : appearing.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            No one has a token here yet.
          </p>
        ) : (
          <ul className="flex flex-wrap gap-x-3 gap-y-1 text-sm">
            {appearing.map((actor) => (
              <li key={actor.id}>
                <Link
                  to={actor.href}
                  className="underline-offset-2 hover:underline"
                  data-testid={`scene-appearing-${actor.id}`}
                >
                  {actor.title}
                </Link>
              </li>
            ))}
          </ul>
        )}
      </Card>
      <LinkedFromPanel
        worldId={worldId}
        kind="SCENE"
        id={sceneId}
        testId="scene-linked-from"
      />
    </div>
  );
}
