import { Ellipsis } from "lucide-react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button.tsx";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@thunderforge/ui/dropdown-menu.tsx";
import type { GalleryActor } from "@/api/actorsGallery";

/** What was chosen for one actor; the page does it. */
export type ActorAction =
  "preview" | "portrait" | "build" | "give" | "offer" | "visible" | "convert";

export const actorMenuId = (actorId: string) => `actor-menu-${actorId}`;

/** Everything this reader may do with one actor, and nothing else. */
export function ActorMenu({
  actor,
  worldId,
  isGm,
  busy,
  onAction,
}: {
  actor: GalleryActor;
  worldId: string;
  isGm: boolean;
  busy: boolean;
  onAction: (action: ActorAction, actor: GalleryActor) => void;
}) {
  const item = (action: ActorAction, label: string) => (
    <DropdownMenuItem
      onSelect={() => onAction(action, actor)}
      data-testid={`actor-action-${action}`}
    >
      {label}
    </DropdownMenuItem>
  );
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          id={actorMenuId(actor.actorId)}
          variant="ghost"
          size="icon"
          className="max-sm:size-11"
          disabled={busy}
          aria-label={`More for ${actor.label}`}
          data-testid={actorMenuId(actor.actorId)}
        >
          <Ellipsis aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="w-auto max-w-72 max-sm:[&_[role=menuitem]]:min-h-10"
      >
        {item("preview", "Preview")}
        {actor.mayEdit ? (
          <DropdownMenuItem asChild data-testid="actor-action-edit">
            <Link to={`/world/${worldId}/actor/${actor.actorId}/edit`}>
              Edit
            </Link>
          </DropdownMenuItem>
        ) : null}
        {actor.mayChangeImagery ? (
          <>
            {item("portrait", "Change portrait")}
            {item("build", "Build look")}
          </>
        ) : null}
        {isGm ? (
          <>
            <DropdownMenuSeparator />
            {actor.isNpc ? (
              <>
                {item(
                  "visible",
                  actor.visibleToPlayers
                    ? "Hide from players"
                    : "Show to players",
                )}
                {item("convert", "Turn into a player character")}
              </>
            ) : actor.player ? (
              <DropdownMenuItem asChild data-testid="actor-action-free">
                <Link
                  to={`/world/${worldId}/players`}
                  className="flex-col items-start! gap-0!"
                >
                  Turn into an NPC
                  <span className="text-xs text-muted-foreground">
                    Played by {actor.player.username}. Free it first, on
                    Players.
                  </span>
                </Link>
              </DropdownMenuItem>
            ) : (
              <>
                {item("give", "Give to a player")}
                {item(
                  "offer",
                  actor.offered
                    ? "Stop letting players pick it"
                    : "Let players pick it",
                )}
                {item("convert", "Turn into an NPC")}
              </>
            )}
          </>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
