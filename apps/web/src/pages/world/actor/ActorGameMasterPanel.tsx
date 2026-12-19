/**
 * Spec 120 FR-008: the Game Master's switches for a character, in one panel.
 *
 * These are about the table, not the character's content: whether players
 * see an NPC, whether its tokens share hit points, whether the holder may
 * change a character's look, and who holds it. So they are usable from view
 * mode as well as edit mode; hiding an NPC should not mean editing it.
 *
 * Moved here from `ActorDetailPage.tsx` whole, each block with its test id
 * and its words. The server checks every switch again (Principle III).
 */
import { useState } from "react";
import { isClaimChanged } from "@/api/actorClaims";
import {
  getActor,
  setActorArtLocked,
  setActorAvailability,
  setActorUnique,
  setActorVisibleToPlayers,
  unclaimActor,
} from "@/api/actors";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { RevealControl } from "@/pages/world/reveals/RevealControl";
import { ActorOwnershipBlock } from "@/pages/world/actor/ActorOwnershipBlock";
import type { WorldActorRecord } from "@/types/actor";
import type { WorldRecord } from "@/types/world";

const subheadingClass =
  "text-xs font-semibold tracking-wide text-muted-foreground uppercase";

export function ActorGameMasterPanel({
  worldId,
  world,
  actor,
  mode,
  onActor,
  onStatus,
}: {
  worldId: string;
  world: WorldRecord | null;
  actor: WorldActorRecord;
  mode: "view" | "edit";
  onActor: (actor: WorldActorRecord) => void;
  onStatus: (status: string | null) => void;
}) {
  const [isUpdatingClaim, setIsUpdatingClaim] = useState(false);
  const [isUpdatingUnique, setIsUpdatingUnique] = useState(false);
  const [isUpdatingVisibility, setIsUpdatingVisibility] = useState(false);
  const [isUpdatingArtLock, setIsUpdatingArtLock] = useState(false);
  const actorId = actor.id;

  /** One switch's write: busy while it runs, its refusal said plainly. */
  const run = async (
    setBusy: (busy: boolean) => void,
    write: () => Promise<WorldActorRecord>,
    failure: string,
  ) => {
    setBusy(true);
    onStatus(null);
    try {
      onActor(await write());
    } catch (err) {
      onStatus(err instanceof Error ? err.message : failure);
    } finally {
      setBusy(false);
    }
  };

  /**
   * Spec 031 FR-034: the release names the claim this page is showing, so
   * the server refuses a release aimed at a binding made since, instead of
   * erasing a player nobody here ever saw.
   */
  const handleUnclaim = async () => {
    const claimant = actor.claimedBy;
    if (!claimant) return;
    setIsUpdatingClaim(true);
    onStatus(null);
    try {
      onActor(await unclaimActor(actorId, claimant.id));
    } catch (err) {
      if (isClaimChanged(err)) {
        const refreshed = await getActor(worldId, actorId).catch(() => null);
        if (refreshed) onActor(refreshed);
        onStatus(
          "Another Game Master changed this character's player — showing who has it now.",
        );
      } else {
        onStatus(
          err instanceof Error ? err.message : "Failed to unclaim character",
        );
      }
    } finally {
      setIsUpdatingClaim(false);
    }
  };

  // The reveal list and the ownership block are cards of their own, so they
  // sit after the panel rather than inside it.
  return (
    <div className="grid min-w-0 gap-4">
      <Card
        className="grid min-w-0 gap-5 p-4"
        data-testid="actor-gm-panel"
        role="region"
        aria-labelledby="actor-gm-panel-title"
      >
        <h2 id="actor-gm-panel-title" className="text-base font-semibold">
          Game Master
        </h2>

        {/* Spec 017 (US3): PC only. Who holds this character, or whether a
          joining player may claim it. */}
        {!actor.isNpc ? (
          <section className="grid gap-2" data-testid="actor-claim-block">
            <h3 className={subheadingClass}>Player claiming</h3>
            {actor.claimedBy ? (
              <div className="flex flex-wrap items-center justify-between gap-3">
                <p className="text-sm text-muted-foreground">
                  Claimed by{" "}
                  <span className="font-medium text-foreground">
                    {actor.claimedBy.username}
                  </span>
                </p>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void handleUnclaim()}
                  disabled={isUpdatingClaim}
                >
                  {isUpdatingClaim ? "Un-claiming..." : "Un-claim"}
                </Button>
              </div>
            ) : (
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={actor.availableForClaim}
                  disabled={isUpdatingClaim}
                  onChange={(e) =>
                    void run(
                      setIsUpdatingClaim,
                      () => setActorAvailability(actorId, e.target.checked),
                      "Failed to update availability",
                    )
                  }
                />
                Available for a joining player to claim
              </label>
            )}
          </section>
        ) : null}

        {/* Spec 044 FR-030b: PC only. Locks the holder out of changing the
          portrait and token; nothing else is locked. */}
        {!actor.isNpc ? (
          <section className="grid gap-2" data-testid="actor-art-lock-block">
            <h3 className={subheadingClass}>Look</h3>
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                data-testid="actor-art-lock-toggle"
                checked={actor.artLocked}
                disabled={isUpdatingArtLock}
                onChange={(e) =>
                  void run(
                    setIsUpdatingArtLock,
                    () => setActorArtLocked(actorId, e.target.checked),
                    "Failed to lock this character's look",
                  )
                }
              />
              Lock this character&apos;s look (portrait and token)
            </label>
            <p className="text-sm text-muted-foreground">
              {actor.artLocked
                ? "Locked: the player holding this character cannot change its portrait or token."
                : "The player holding this character may change its portrait and token, if the world allows it."}{" "}
              The sheet is not locked, and you may still change the look.
            </p>
          </section>
        ) : null}

        {/* Owner decision 2026-09-15: NPC only. Whether players see it at all;
          the server withholds a hidden NPC from every player. */}
        {actor.isNpc ? (
          <section className="grid gap-2" data-testid="actor-visibility-block">
            <h3 className={subheadingClass}>Players</h3>
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                data-testid="actor-visible-toggle"
                checked={actor.visibleToPlayers}
                disabled={isUpdatingVisibility}
                onChange={(e) =>
                  void run(
                    setIsUpdatingVisibility,
                    () => setActorVisibleToPlayers(actorId, e.target.checked),
                    "Failed to change who sees the NPC",
                  )
                }
              />
              Visible to players
            </label>
            <p className="text-sm text-muted-foreground">
              {actor.visibleToPlayers
                ? "Players see this NPC in the character list and can open its sheet."
                : "Hidden: players cannot find this NPC in any list or open its sheet."}{" "}
              A token&apos;s name follows its own setting either way.
            </p>
          </section>
        ) : null}

        {/* Spec 046 FR-016: NPC only. A unique NPC's tokens share its hit
          points; any other NPC's tokens are copies. */}
        {actor.isNpc ? (
          <section className="grid gap-2" data-testid="actor-unique-block">
            <h3 className={subheadingClass}>On the board</h3>
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                data-testid="actor-unique-toggle"
                checked={actor.isUnique}
                disabled={isUpdatingUnique}
                onChange={(e) =>
                  void run(
                    setIsUpdatingUnique,
                    () => setActorUnique(actorId, e.target.checked),
                    "Failed to mark the NPC unique",
                  )
                }
              />
              Unique — a named individual, placed linked to this sheet
            </label>
            <p className="text-sm text-muted-foreground">
              {actor.isUnique
                ? "New tokens share this NPC's hit points."
                : "New tokens are copies, each with hit points of their own."}{" "}
              Tokens already placed keep what they are.
            </p>
          </section>
        ) : null}
      </Card>
      {/* Spec 105 (FR-019): who the Game Master has shown this NPC. */}
      {actor.isNpc ? (
        <RevealControl
          worldId={worldId}
          target="ACTOR"
          targetId={actor.id}
          note="Shown, a hidden NPC opens for those players and is listed among who their character has met."
        />
      ) : null}

      {mode === "edit" ? (
        <ActorOwnershipBlock
          actorId={actorId}
          worldId={worldId}
          world={world}
        />
      ) : null}
    </div>
  );
}
