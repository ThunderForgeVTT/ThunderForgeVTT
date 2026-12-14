import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import {
  ACTOR_IMAGE_PORTRAIT,
  getWorldActorImages,
  type ActorImageRecord,
} from "@/api/actors";
import { imageForRole } from "@/pages/world/actor/actorImagery";
import type { WorldActorRecord } from "@/types/actor";

/**
 * Spec 105 (FR-016): the player's home leads with who they are playing.
 * Their portrait and name, the way to their sheet, and a switcher when
 * they hold more than one character. With none, the way to choose one.
 */
export function PlayerCharacterCard({
  worldId,
  characters,
  focus,
  onChoose,
}: {
  worldId: string;
  characters: WorldActorRecord[] | null;
  focus: WorldActorRecord | null;
  onChoose: (actorId: string) => void;
}) {
  const [images, setImages] = useState<Record<string, ActorImageRecord[]>>({});
  useEffect(() => {
    let active = true;
    getWorldActorImages(worldId)
      .then((byActor) => active && setImages(byActor))
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [worldId]);

  if (characters === null) {
    return (
      <Card
        className="h-32 animate-pulse p-5"
        data-testid="player-card-loading"
      >
        <span className="sr-only">Loading your character</span>
      </Card>
    );
  }

  if (!focus) {
    return (
      <Card className="grid gap-3 p-5" data-testid="player-card-none">
        <h3 className="text-lg font-semibold">
          You have no character here yet
        </h3>
        <p className="text-sm text-muted-foreground">
          Choose one the Game Master has made available, or make your own if
          this table allows it.
        </p>
        <Button
          asChild
          variant="primary"
          icon="actors"
          className="justify-self-start"
        >
          <Link
            to={`/world/${worldId}/actor-select`}
            data-testid="player-card-choose"
          >
            Choose your character
          </Link>
        </Button>
      </Card>
    );
  }

  const portrait = imageForRole(images[focus.id], ACTOR_IMAGE_PORTRAIT);
  return (
    <Card
      className="grid gap-4 p-5 sm:grid-cols-[auto_minmax(0,1fr)]"
      data-testid="player-card"
    >
      {portrait ? (
        <img
          src={portrait.thumbnailUrl}
          alt={`Portrait of ${focus.label}`}
          className="h-32 w-24 rounded-md border border-border object-cover"
          data-testid="player-card-portrait"
        />
      ) : (
        <div
          aria-hidden
          className="grid h-32 w-24 place-items-center rounded-md border border-dashed border-border text-3xl font-semibold text-muted-foreground"
        >
          {focus.label.slice(0, 1).toUpperCase()}
        </div>
      )}
      <div className="grid min-w-0 content-start gap-2">
        <p className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
          You are playing
        </p>
        <h3
          className="text-2xl font-semibold break-words"
          data-testid="player-card-name"
        >
          {focus.label}
        </h3>
        {focus.description ? (
          <p
            className="line-clamp-3 max-w-[70ch] text-sm text-muted-foreground"
            title={focus.description}
          >
            {focus.description}
          </p>
        ) : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button asChild variant="secondary" icon="quill">
            <Link
              to={`/world/${worldId}/actor/${focus.id}/view`}
              data-testid="player-card-open-sheet"
            >
              Open sheet
            </Link>
          </Button>
          {characters.length > 1 ? (
            <label className="flex items-center gap-2 text-sm">
              <span className="text-muted-foreground">Playing as</span>
              <select
                className="rounded-md border border-border bg-background px-2 py-1"
                value={focus.id}
                onChange={(event) => onChoose(event.target.value)}
                data-testid="player-card-switch"
              >
                {characters.map((actor) => (
                  <option key={actor.id} value={actor.id}>
                    {actor.label}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
        </div>
      </div>
    </Card>
  );
}
