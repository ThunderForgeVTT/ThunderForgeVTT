import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { getWorldMembers, type WorldMemberRecord } from "@/api/worldMembers";
import { setViewAs } from "@/api/viewAs";

/** Enters or leaves a view-as; a fresh load reads everything again for the new viewer. */
export function switchViewAs(
  worldId: string,
  member: { userId: string; username: string } | null,
) {
  setViewAs(member ? { worldId, ...member } : null);
  window.location.assign(`/world/${worldId}`);
}

/**
 * Spec 105 (FR-016a): the Game Master checks what a player sees. Reads
 * only: while it is on, the server refuses every change.
 */
export function ViewAsControl({ worldId }: { worldId: string }) {
  const [members, setMembers] = useState<WorldMemberRecord[] | null>(null);
  const [chosen, setChosen] = useState("");
  useEffect(() => {
    let active = true;
    getWorldMembers(worldId)
      .then((rows) => active && setMembers(rows))
      .catch(() => active && setMembers([]));
    return () => {
      active = false;
    };
  }, [worldId]);

  const players = (members ?? []).filter((m) => m.role === "Player");
  if (members !== null && players.length === 0) return null;
  const member = players.find((m) => m.userId === chosen) ?? players[0];

  return (
    <div className="grid gap-2" data-testid="view-as-control">
      <h3 className="text-sm font-semibold">See a player's view</h3>
      <p className="text-xs text-muted-foreground">
        The world as they see it, hidden things hidden. Nothing can be changed
        while you look.
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label="Player to see as"
          className="rounded-md border border-border bg-background px-2 py-1 text-sm"
          value={member?.userId ?? ""}
          onChange={(event) => setChosen(event.target.value)}
          disabled={members === null}
          data-testid="view-as-select"
        >
          {players.map((m) => (
            <option key={m.userId} value={m.userId}>
              {m.username}
            </option>
          ))}
        </select>
        <Button
          variant="secondary"
          icon="actors"
          disabled={!member}
          onClick={() => member && switchViewAs(worldId, member)}
          data-testid="view-as-start"
        >
          See as {member?.username ?? "…"}
        </Button>
      </div>
    </div>
  );
}

/** Spec 105 (FR-016a): across the frame while a Game Master sees as a player. */
export function ViewAsBanner({
  worldId,
  username,
}: {
  worldId: string;
  username: string;
}) {
  return (
    <div
      role="status"
      className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-amber-500/60 bg-amber-500/15 px-4 py-2 text-sm"
      data-testid="view-as-banner"
    >
      <span>
        Seeing <strong>{username}</strong>'s view, changes are off · The board
        is not covered
      </span>
      <Button
        size="sm"
        variant="secondary"
        icon="arrow-left"
        onClick={() => switchViewAs(worldId, null)}
        data-testid="view-as-exit"
      >
        Back to my view
      </Button>
    </div>
  );
}
