import { useEffect, useState } from "react";
import { isAlreadyClaimed, setPlayerCharacterBinding } from "@/api/actorClaims";
import type { GalleryActor } from "@/api/actorsGallery";
import { getWorldMembers, type WorldMemberRecord } from "@/api/worldMembers";
import { isWorldMemberRole, runsTheWorld } from "@/types/world";
import { Button } from "@thunderforge/ui/button.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";

const mayPlay = (member: WorldMemberRecord, worldId: string) =>
  // The world's creator is listed without a membership, so can hold none.
  member.id !== worldId &&
  !(isWorldMemberRole(member.role) && runsTheWorld(member.role));

/** Spec 132 FR-008: hands an unassigned character to a player who has none. */
export function GiveActorDialog({
  actor,
  worldId,
  onClose,
  onGiven,
  restoreFocus,
}: {
  actor: GalleryActor;
  worldId: string;
  onClose: () => void;
  onGiven: (username: string) => void;
  restoreFocus: () => void;
}) {
  const [members, setMembers] = useState<WorldMemberRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    getWorldMembers(worldId)
      .then((read) => {
        if (active) setMembers(read.filter((one) => mayPlay(one, worldId)));
      })
      .catch(() => {
        if (active)
          setError("The players couldn't be read. Close this and try again.");
      });
    return () => {
      active = false;
    };
  }, [worldId]);

  const give = async (member: WorldMemberRecord) => {
    setBusy(true);
    setError(null);
    try {
      await setPlayerCharacterBinding(worldId, member.id, actor.actorId);
      onGiven(member.username);
      onClose();
    } catch (err) {
      setError(
        isAlreadyClaimed(err)
          ? `Someone else is already playing ${actor.label}.`
          : err instanceof Error
            ? err.message
            : "That didn't work.",
      );
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent
        className="sm:max-w-md"
        data-testid="give-actor-dialog"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          restoreFocus();
        }}
      >
        <DialogHeader>
          <DialogTitle className="wrap-anywhere">
            Give {actor.label} to a player
          </DialogTitle>
          <DialogDescription>
            {members?.length && members.every((it) => it.claimedActor)
              ? "Everyone here plays a character already. Free one first, or invite another player."
              : "They play it from now on, and can edit its sheet."}
          </DialogDescription>
        </DialogHeader>
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        ) : null}
        {members === null ? (
          error ? null : (
            <p className="text-sm text-muted-foreground">Loading players…</p>
          )
        ) : members.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            No players in this world yet. Invite them from Players.
          </p>
        ) : (
          <ul className="grid max-h-80 gap-1.5 overflow-y-auto">
            {members.map((member) => (
              <li key={member.id}>
                <Button
                  variant="outline"
                  className="h-auto min-h-11 w-full justify-between gap-3 px-3 py-2"
                  disabled={busy || member.claimedActor !== null}
                  onClick={() => void give(member)}
                  data-testid="give-actor-player"
                >
                  <span className="truncate font-medium">
                    {member.username}
                  </span>
                  {member.claimedActor ? (
                    <span className="truncate font-normal">
                      Plays {member.claimedActor.label}
                    </span>
                  ) : null}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </DialogContent>
    </Dialog>
  );
}
