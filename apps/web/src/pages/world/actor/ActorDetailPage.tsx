import { createElement, useEffect, useState } from "react";
import { RevealControl } from "@/pages/world/reveals/RevealControl";
import { AttestationDialog } from "@/components/legal/AttestationDialog";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import {
  Link,
  Navigate,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { isClaimChanged } from "@/api/actorClaims";
import { createActorShareLink, revokeActorShareLink } from "@/api/actorShares";
import {
  getActor,
  getActorAiAssisted,
  setActorAvailability,
  setActorArtLocked,
  setActorUnique,
  setActorVisibleToPlayers,
  unclaimActor,
  updateActor,
} from "@/api/actors";
import { getWorld } from "@/api/world";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { useAuth } from "@/hooks/useAuth";
import { useWorldRole } from "@/hooks/useWorldRole";
import { ActorAbilitiesPanel } from "@/pages/world/actor/ActorAbilitiesPanel";
import { ActorImageryPanel } from "@/pages/world/actor/ActorImageryPanel";
import { ActorInventoryPanel } from "@/pages/world/actor/ActorInventoryPanel";
import { LinkedFromPanel } from "@/pages/world/links/LinkedFromPanel";
import { ActorDescriptionText } from "@/pages/world/links/DescriptionText";
import { ActorLorePanel } from "@/pages/world/actor/ActorLorePanel";
import { ActorLogCard } from "@/pages/world/actor/ActorLogCard";
import { ActorOwnershipBlock } from "@/pages/world/actor/ActorOwnershipBlock";
import { ActorRollsPanel } from "@/pages/world/actor/ActorRollsPanel";
import { ActorStatBlockPanel } from "@/pages/world/actor/ActorStatBlockPanel";
import { useWorldPageArea } from "@/layouts/world-frame/WorldFrameContext";
import { startActorAccessEventSync } from "@/engine/world/sync/actorAccess";
import { startSheetImportEventSync } from "@/engine/world/sync/sheetImport";
import { subscribeToWorldEvents } from "@/engine/world/sync/subscriptionClient";
import { mayEditActor } from "@/pages/world/actor/actorEditRight";
import { BringInSheetButton } from "@/pages/world/actor/import/BringInSheetButton";
import { DndBeyondActorLink } from "@/pages/world/actor/import/DndBeyondActorLink";
import { DeleteActorButton } from "@/pages/world/actor/DeleteActorButton";
import { ImportHistory } from "@/pages/world/actor/import/ImportHistory";
import { PackActorSheet } from "@/pages/world/actor/PackActorSheet";
import { SystemChecksPanel } from "@/pages/world/actor/SystemChecksPanel";
import { resolvePanel } from "@/panels/systemPanels";
import { resolveActorSheet } from "@/pages/world/actor/systemActorSheets";
import type { WorldActorRecord } from "@/types/actor";
import type { WorldRecord } from "@/types/world";
import { DescriptionEditor } from "@/pages/world/links/DescriptionEditor";
import { AiAssistedTag } from "@thunderforge/ui/ai-assisted-tag.tsx";
import type { AiAssistedTagData } from "@thunderforge/ui/ai-assisted-label.ts";

export interface ActorDetailPageProps {
  mode: "view" | "edit";
}

/**
 * Spec 010 (US4): `/world/:id/actor/:actorId/view` and `.../edit` —
 * dedicated, linkable actor detail routes. View mode is available to
 * anyone with at least Viewer access (default); edit mode requires
 * Editor-or-Owner `myPermissionLevel` (server-enforced regardless of this
 * client-side redirect, FR-011). DM viewers additionally see the
 * ownership block (US3) and a "Share" action (US5, Owner-level only).
 */
export default function ActorDetailPage({ mode }: ActorDetailPageProps) {
  const { id: worldId = "", actorId = "" } = useParams();
  const navigate = useNavigate();
  // Spec 088 FR-062: opened from the Players screen, the back control goes
  // back there, and the view/edit switch keeps it so.
  const [searchParams] = useSearchParams();
  const fromPlayers = searchParams.get("from") === "players";
  const keepFrom = fromPlayers ? "?from=players" : "";
  const [world, setWorld] = useState<WorldRecord | null>(null);
  const [actor, setActor] = useState<WorldActorRecord | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  // Spec 107 FR-013: read beside the actor, and again on each mode change,
  // so an edit made here shows its editor when the page returns to view.
  const [aiAssisted, setAiAssisted] = useState<AiAssistedTagData | null>(null);
  useEffect(() => {
    let active = true;
    getActorAiAssisted(worldId, actorId)
      .then((tag) => {
        if (active) setAiAssisted(tag);
      })
      .catch(() => {
        if (active) setAiAssisted(null);
      });
    return () => {
      active = false;
    };
  }, [worldId, actorId, mode]);
  const [label, setLabel] = useState("");
  const [description, setDescription] = useState("");
  const [isNpc, setIsNpc] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [shareLink, setShareLink] = useState<string | null>(null);
  const [shareLinkId, setShareLinkId] = useState<string | null>(null);
  const [isSharing, setIsSharing] = useState(false);
  /**
   * Spec 039 FR-001: this path published a character — readable without
   * an account since ADR-071 — having asked the person nothing. The Share
   * button now opens the agreement rather than minting a link.
   */
  const [askingToShare, setAskingToShare] = useState(false);
  const [isRevoking, setIsRevoking] = useState(false);
  const [isUpdatingClaim, setIsUpdatingClaim] = useState(false);
  const [isUpdatingUnique, setIsUpdatingUnique] = useState(false);
  const [isUpdatingVisibility, setIsUpdatingVisibility] = useState(false);
  const [isUpdatingArtLock, setIsUpdatingArtLock] = useState(false);
  // Bumped when a stat block is applied: the sheet and the ability list
  // each fetched once on mount, and both are now out of date.
  const [sheetVersion, setSheetVersion] = useState(0);
  const { isGm: isDm } = useWorldRole(worldId, world);
  const { user } = useAuth();

  // Reset during render rather than at the top of the effect below: this
  // is state derived from the arguments, and doing it in the effect commits
  // one render pairing the new key with the previous key's data.
  useResetOnChange(`${worldId}|${actorId}`, () => {
    setIsLoading(true);
  });

  useEffect(() => {
    let active = true;

    Promise.all([getWorld(worldId), getActor(worldId, actorId)])
      .then(([worldResult, actorResult]) => {
        if (!active) {
          return;
        }
        setWorld(worldResult);
        setActor(actorResult);
        if (actorResult) {
          setLabel(actorResult.label);
          setDescription(actorResult.description ?? "");
          setIsNpc(actorResult.isNpc);
        }
      })
      .finally(() => {
        if (active) {
          setIsLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [worldId, actorId]);

  // Spec 063 SC-003: what this caller may do to the character can change
  // while the page is open — they claim it, the Game Master releases it, or
  // the ownership block is edited — and `myPermissionLevel` is read once
  // above. The event says only that access to an actor changed, so the actor
  // is read again and the server says what this caller now holds.
  //
  // Only the actor is replaced. The form fields are left alone: somebody
  // losing or gaining access is no reason to discard what they have typed.
  useEffect(() => {
    let active = true;
    const stop = startActorAccessEventSync(
      {
        onActorAccessChanged: (changedActorId) => {
          if (changedActorId !== actorId) {
            return;
          }
          void getActor(worldId, actorId)
            // Spec 118: null once a Game Master deleted it.
            .then((fresh) => active && setActor(fresh))
            // A re-read that fails leaves the page as it was. The server
            // still refuses whatever this caller may no longer do.
            .catch(() => undefined);
        },
      },
      // Not play: this page stays open to a world's members while its play
      // is paused, as `WorldAppearance` explains for the same choice.
      subscribeToWorldEvents(worldId, { announcePause: false }),
    );
    return () => {
      active = false;
      stop();
    };
  }, [worldId, actorId]);

  // Spec 048: an import, a rollback, or an adoption of staged content the
  // character carries rewrites its sheet fields and links. Unlike an access
  // change, this is a deliberate rewrite of the character, so the name and
  // description are taken from the server, and every panel that reads the
  // sheet or its links remounts on `sheetVersion`.
  useEffect(() => {
    let active = true;
    const stop = startSheetImportEventSync(
      {
        onActorSheetChanged: (changedActorId) => {
          if (changedActorId !== actorId) {
            return;
          }
          void getActor(worldId, actorId)
            .then((fresh) => {
              if (!active || !fresh) {
                return;
              }
              setActor(fresh);
              setLabel(fresh.label);
              setDescription(fresh.description ?? "");
              setSheetVersion((version) => version + 1);
            })
            .catch(() => undefined);
        },
      },
      subscribeToWorldEvents(worldId, { announcePause: false }),
    );
    return () => {
      active = false;
      stop();
    };
  }, [worldId, actorId]);

  // Spec 105 US1: the frame marks NPCs or Players, which only the actor
  // knows.
  useWorldPageArea(actor ? (actor.isNpc ? "npcs" : "players") : null);

  if (isLoading) {
    return <Loader fullScreen label="Loading actor" />;
  }

  if (!actor) {
    return (
      <Container>
        <main className="grid min-h-[60vh] place-items-center py-16">
          <Card className="grid gap-3 p-6 text-center">
            <h1 className="text-xl font-semibold">Actor not found</h1>
            <p className="text-muted-foreground">
              This actor doesn't exist or you don't have access to it.
            </p>
            <Link
              to={`/world/${worldId}`}
              className="text-primary hover:underline"
            >
              Back to the world
            </Link>
          </Card>
        </main>
      </Container>
    );
  }

  // FR-011: a Viewer-only caller reaching /edit is redirected to /view —
  // the server independently rejects the mutation regardless (Principle III).
  if (mode === "edit" && actor.myPermissionLevel === "VIEWER") {
    return (
      <Navigate
        to={`/world/${worldId}/actor/${actorId}/view${keepFrom}`}
        replace
      />
    );
  }

  const canEdit = mayEditActor(actor);
  /** Spec 044 FR-030: this caller is the player holding the character. */
  const heldByMe = !!user && actor.claimedBy?.userId === user.id;

  /**
   * Re-read the actor from the server.
   *
   * Handed to the lore panel rather than letting it hold its own copy of the
   * backlinks: whether an entry links here is the server's answer, and a panel
   * that appended to a list of its own would show a link this page's next load
   * would not.
   */
  const refreshActor = async () => {
    const fresh = await getActor(worldId, actorId);
    if (fresh) {
      setActor(fresh);
    }
  };
  const canShare = actor.myPermissionLevel === "OWNER";

  const handleSave = async () => {
    setIsSaving(true);
    setStatus(null);
    try {
      const updated = await updateActor({ actorId, label, isNpc, description });
      setActor(updated);
      setStatus("Saved.");
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Failed to save actor");
    } finally {
      setIsSaving(false);
    }
  };

  /**
   * `termsVersionId` comes from the dialog, which got it from the server in
   * the same request that gave it the words. Nothing here constructs it, and
   * nothing here can publish without it (FR-014).
   */
  const handleShare = async (termsVersionId: string) => {
    setAskingToShare(false);
    setIsSharing(true);
    setStatus(null);
    try {
      const link = await createActorShareLink(actorId, termsVersionId);
      const url = `${window.location.origin}/shared/actor/${link.shareCode}`;
      setShareLink(url);
      setShareLinkId(link.id);
      await navigator.clipboard.writeText(url).catch(() => {});
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to create share link",
      );
    } finally {
      setIsSharing(false);
    }
  };

  const handleToggleAvailability = async (available: boolean) => {
    setIsUpdatingClaim(true);
    setStatus(null);
    try {
      const updated = await setActorAvailability(actorId, available);
      setActor(updated);
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to update availability",
      );
    } finally {
      setIsUpdatingClaim(false);
    }
  };

  /** Spec 044 FR-030b: locks the look only; the sheet is untouched. */
  const handleToggleArtLocked = async (locked: boolean) => {
    setIsUpdatingArtLock(true);
    setStatus(null);
    try {
      setActor(await setActorArtLocked(actorId, locked));
    } catch (err) {
      setStatus(
        err instanceof Error
          ? err.message
          : "Failed to lock this character's look",
      );
    } finally {
      setIsUpdatingArtLock(false);
    }
  };

  const handleToggleUnique = async (unique: boolean) => {
    setIsUpdatingUnique(true);
    setStatus(null);
    try {
      const updated = await setActorUnique(actorId, unique);
      setActor(updated);
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to mark the NPC unique",
      );
    } finally {
      setIsUpdatingUnique(false);
    }
  };

  const handleToggleVisibleToPlayers = async (visible: boolean) => {
    setIsUpdatingVisibility(true);
    setStatus(null);
    try {
      const updated = await setActorVisibleToPlayers(actorId, visible);
      setActor(updated);
    } catch (err) {
      setStatus(
        err instanceof Error
          ? err.message
          : "Failed to change who sees the NPC",
      );
    } finally {
      setIsUpdatingVisibility(false);
    }
  };

  /**
   * Spec 031 FR-034: the release names the claim this page is showing.
   *
   * This screen is one of three writers of the claim relation, and the
   * slowest to notice a change — it is opened, read once, and left sitting.
   * Naming the claimant makes the server refuse a release aimed at a
   * binding made since, instead of erasing a player nobody here ever saw.
   * A re-read before releasing was the alternative and settles nothing: it
   * would just move the same stale window a few milliseconds later.
   */
  const handleUnclaim = async () => {
    const claimant = actor?.claimedBy;
    if (!claimant) {
      return;
    }
    setIsUpdatingClaim(true);
    setStatus(null);
    try {
      const updated = await unclaimActor(actorId, claimant.id);
      setActor(updated);
    } catch (err) {
      if (isClaimChanged(err)) {
        // Show what is actually true now rather than what the button
        // was offering to undo.
        const refreshed = await getActor(worldId, actorId).catch(() => null);
        if (refreshed) {
          setActor(refreshed);
        }
        setStatus(
          "Another Game Master changed this character's player — showing who has it now.",
        );
      } else {
        setStatus(
          err instanceof Error ? err.message : "Failed to unclaim character",
        );
      }
    } finally {
      setIsUpdatingClaim(false);
    }
  };

  const handleRevokeShare = async () => {
    if (!shareLinkId) {
      return;
    }
    setIsRevoking(true);
    setStatus(null);
    try {
      await revokeActorShareLink(shareLinkId);
      setShareLink(null);
      setShareLinkId(null);
      setStatus("Share link revoked.");
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to revoke share link",
      );
    } finally {
      setIsRevoking(false);
    }
  };

  return (
    // Spec 105 US1: inside the world's frame, whose `WorldAppearance` gives
    // the sheet the world's chosen pack (spec 032).
    <>
      <SEO
        title={`${actor.label} — ${mode === "edit" ? "Edit" : "View"}`}
        description="Actor detail"
        noindex
      />
      {/* Spec 088 US3 (contracts/layouts.md): the page's own wrapper, as wide
          as the world's other pages. Spec 100 US5: from `lg`, column A is a
          rail (who the character is) and the sheet takes the rest, with C
          (the rolls and the Game Master's switches) under it. Column B is a
          container, so the system sheet lays out by its own width. */}
      <div className="grid w-full min-w-0 gap-6" data-testid="actor-view">
        <Button
          variant="ghost"
          size="sm"
          icon="arrow-left"
          className="justify-self-start"
          onClick={() =>
            navigate(
              fromPlayers ? `/world/${worldId}/players` : `/world/${worldId}`,
            )
          }
          data-testid="actor-back"
        >
          {fromPlayers ? "Back to players" : "Back to world"}
        </Button>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              {actor.isNpc ? "NPC" : "Player Character"}
            </p>
            <h1 className="text-2xl font-semibold">{actor.label}</h1>
            {aiAssisted ? (
              <AiAssistedTag tag={aiAssisted} className="mt-1" />
            ) : null}
          </div>
          <div className="flex gap-2">
            {canEdit && mode === "view" ? (
              <Button
                variant="secondary"
                onClick={() =>
                  navigate(`/world/${worldId}/actor/${actorId}/edit${keepFrom}`)
                }
              >
                Edit
              </Button>
            ) : null}
            {mode === "view" ? (
              <>
                <BringInSheetButton worldId={worldId} actor={actor} />
                <DndBeyondActorLink worldId={worldId} actor={actor} />
              </>
            ) : null}
            {isDm && mode === "view" ? (
              <DeleteActorButton worldId={worldId} actor={actor} />
            ) : null}
            {canShare ? (
              <Button
                variant="secondary"
                icon="link"
                onClick={() => setAskingToShare(true)}
                disabled={isSharing}
              >
                {isSharing ? "Sharing..." : "Share"}
              </Button>
            ) : null}
          </div>
        </div>

        {askingToShare && !shareLink ? (
          <AttestationDialog
            publishing="character"
            busy={isSharing}
            onAgree={(termsVersionId) => void handleShare(termsVersionId)}
            onCancel={() => setAskingToShare(false)}
          />
        ) : null}

        {shareLink ? (
          <Card className="grid gap-2 p-4">
            <p className="text-sm text-muted-foreground">
              Share link copied to clipboard:
            </p>
            <Input readOnly value={shareLink} data-testid="share-link-input" />
            <Button
              variant="ghost"
              size="sm"
              className="justify-self-start"
              onClick={() => void handleRevokeShare()}
              disabled={isRevoking}
            >
              {isRevoking ? "Revoking..." : "Revoke link"}
            </Button>
          </Card>
        ) : null}

        <div
          className="grid items-start gap-6 lg:grid-cols-[minmax(16rem,20rem)_minmax(0,1fr)]"
          data-testid="actor-view-grid"
        >
          <div
            className="grid min-w-0 content-start gap-6 lg:row-span-2"
            data-testid="actor-view-column-a"
          >
            {/*
          Owner, 2026-09-15: "This screen doesn't show the ability to upload
          icons, which is a pain, especially for the Genie system. I expected
          to see a token and/or a portrait."

          The same panel the NPC editor mounts, not a second uploader. Spec
          031's context recorded the gap and it stayed open: a portrait and a
          token could only be set from `/world/:id/compendium/npc/:id/edit`,
          which is a Game Master's route for NPCs — so the page where a
          player's own character lives had no imagery controls at all, and the
          one way to give a character a face was a screen that character never
          appears on.

          Who is offered the controls is the server's answer, not this page's:
          `myMayChangeImagery` is B6 of spec 044 (ADR-105), the rule
          `uploadActorImage` itself enforces — Editor or above granted by hand,
          or the player holding this character while the world allows it and
          the Game Master has not locked its look (the Editor a claim grants
          does not get past either switch: spec 063 FR-009). The server refuses the upload
          regardless (Constitution Principle III); this only decides what is
          offered.

          Both modes, since spec 044 phase (c). A holder has been able to
          reach /edit since spec 063 gave a claim Editor, but the view route
          is where a player lands on their own character, and the look is as
          much theirs to change there. Everyone else sees the pictures
          without the controls.
        */}
            <div className="grid gap-3">
              <ActorImageryPanel
                worldId={worldId}
                actorId={actorId}
                actorLabel={actor.label}
                canEdit={actor.myMayChangeImagery}
              />
              {heldByMe && !actor.myMayChangeImagery ? (
                <p
                  className="text-sm text-muted-foreground"
                  data-testid="actor-imagery-refusal"
                >
                  {actor.artLocked
                    ? "The Game Master has locked this character's look."
                    : world?.allowPlayerActorArt === false
                      ? "The Game Master has turned off players changing their character's art in this world."
                      : null}
                </p>
              ) : null}
            </div>

            <Card className="grid gap-4 p-6">
              {mode === "edit" ? (
                <>
                  <Field label="Name" htmlFor="actor-label">
                    <Input
                      id="actor-label"
                      value={label}
                      onChange={(e) => setLabel(e.target.value)}
                    />
                  </Field>
                  <div className="grid gap-1.5">
                    <span className="text-sm font-medium">Description</span>
                    <DescriptionEditor
                      worldId={worldId}
                      value={description}
                      onChange={setDescription}
                      testId="actor-description-editor"
                    />
                  </div>
                  <label className="flex items-center gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={!isNpc}
                      onChange={(e) => setIsNpc(!e.target.checked)}
                    />
                    This is a player character
                  </label>
                  <div className="flex gap-3">
                    <Button
                      onClick={() => void handleSave()}
                      disabled={isSaving}
                    >
                      {isSaving ? "Saving..." : "Save"}
                    </Button>
                    <Button
                      variant="ghost"
                      onClick={() =>
                        navigate(
                          `/world/${worldId}/actor/${actorId}/view${keepFrom}`,
                        )
                      }
                    >
                      Cancel
                    </Button>
                  </div>
                  {status ? (
                    <StatusBadge
                      variant={status === "Saved." ? "success" : "danger"}
                    >
                      {status}
                    </StatusBadge>
                  ) : null}
                </>
              ) : (
                <div className="grid gap-2">
                  <p className="text-sm text-muted-foreground">
                    Classification:{" "}
                    {actor.isNpc ? "Non-Player Character" : "Player Character"}
                  </p>
                  <p className="text-sm text-muted-foreground">
                    Type: {actor.actorType}
                  </p>
                  {actor.gameSystemId ? (
                    <p className="text-sm text-muted-foreground">
                      Game system: {actor.gameSystemId}
                    </p>
                  ) : null}
                  <ActorDescriptionText
                    worldId={worldId}
                    actorId={actor.id}
                    text={actor.description}
                    className="max-w-prose"
                  />
                </div>
              )}
            </Card>
          </div>

          <div
            className="@container grid min-w-0 content-start gap-6"
            data-testid="actor-view-column-b"
          >
            {(() => {
              // Spec 032. The registry had one hand-written entry, so six of the
              // seven bundled systems had no character sheet at all — its own
              // header said adding a system should not mean editing this page, and
              // it meant exactly that.
              //
              // The pack-driven sheet is the sheet now: the server publishes what
              // the system declares and the world's interface pack says how to lay
              // it out, so a system gets a sheet by having a manifest. A pack's own
              // container survives only for what a declared-value sheet cannot do —
              // editing a level and recomputing a resource from it, say — and where
              // one exists it is still what mounts, because replacing it would be
              // removing working behaviour rather than generalising it.
              //
              // Which container that is, is no longer written here or anywhere else
              // in shared code: `resolveActorSheet` finds the ones bundled packs
              // ship. `null` covers all three ways there can be nothing to mount.
              //
              // `createElement` with a lowercase local, for the reason
              // `InPaneCharacterSheet` writes out at its own mount point: a
              // component value chosen at render time is what
              // `react-hooks/static-components` exists to catch, and the rule
              // cannot see that this one comes from a module-level registry keyed
              // by a string. Writing the call out keeps the rule on everywhere
              // else rather than disabling it here.
              const sheet = resolveActorSheet(actor.gameSystemId);
              return sheet ? (
                createElement(sheet, {
                  // Prefixed: the abilities panel below is a sibling that also
                  // remounts on `sheetVersion`, and two siblings with one key
                  // left the old sheet on the page beside the new one.
                  key: `sheet-${sheetVersion}`,
                  actor,
                  canEdit: canEdit && mode === "edit",
                })
              ) : (
                <PackActorSheet
                  key={`sheet-${sheetVersion}`}
                  actorId={actorId}
                />
              );
            })()}

            {/* GM-only, NPC-only: put one of the system's stat blocks on this
            creature. Nothing renders for a system that ships none; which
            systems do is found by `systemStatBlocks.ts`, not written here. */}
            {isDm && actor.isNpc && mode === "edit" ? (
              <ActorStatBlockPanel
                actor={actor}
                onApplied={() => setSheetVersion((version) => version + 1)}
              />
            ) : null}

            {/* Spec 048 US5: the sheets brought onto this character. Remounts
            on an import or a rollback, so the list reads again. */}
            <ImportHistory
              key={`history-${sheetVersion}`}
              actorId={actorId}
              isGm={isDm}
            />

            {/* Spec 036 US3b (FR-036): rolling a check from the sheet. Renders
            nothing at all for a system that declares none, which is seven of
            the eight bundled packs — FR-037 is an absence, not a message. */}
            <SystemChecksPanel worldId={worldId} actorId={actorId} />

            <ActorInventoryPanel
              key={`inventory-${sheetVersion}`}
              actorId={actorId}
              worldId={worldId}
              canManage={canEdit}
            />

            {/* Spec 025 (T055): known abilities, beside inventory. `canManage` is
            the ACTOR's own permission (FR-022) — not the caller's permission on
            any ability — and, matching inventory, it is available from the view
            route rather than gated on `mode === "edit"`. */}
            <ActorAbilitiesPanel
              key={`abilities-${sheetVersion}`}
              actorId={actorId}
              worldId={worldId}
              gameSystemId={actor.gameSystemId}
              canManage={canEdit}
            />

            {/* Whatever this actor's system contributes to an NPC's page — spec
            020's shop is one such panel, and this page used to name it and
            the system that ships it (`032/T108`). Only `isNpc` survives the
            move, because whether an actor is an NPC is a fact about the
            actor rather than a decision about a game system; everything
            else, including whether a non-GM viewer sees an empty shop, is
            the panel's own. */}
            {actor.isNpc
              ? (() => {
                  // `createElement` with a lowercase local, for the same reason
                  // the sheet above writes its call out: a component value chosen
                  // at render time from a registry keyed by a string is what
                  // `react-hooks/static-components` exists to catch, and the rule
                  // cannot tell this one is safe.
                  const panel = resolvePanel(actor.gameSystemId, "npc-detail");
                  return panel
                    ? createElement(panel, {
                        worldId,
                        actorId,
                        actor,
                        currentUserId: user?.id,
                        isGm: isDm,
                      })
                    : null;
                })()
              : null}
          </div>

          <div
            className="grid min-w-0 content-start gap-6 lg:col-start-2"
            data-testid="actor-view-column-c"
          >
            {/* Spec 081 US2: the character's rolls, for whoever may play them.
            Rolled here, they animate on the play view's board. */}
            {canEdit ? (
              <ActorRollsPanel worldId={worldId} actor={actor} isGm={isDm} />
            ) : null}

            {/* Spec 012 (T037, FR-006): lore entries that reference this actor —
            and, since spec 031 (FR-039), the place to write or attach one
            without leaving this page. The list itself is unchanged; it moved
            into the panel because a list and the controls that add to it are
            one thing to the person looking at them. */}
            <ActorLorePanel
              worldId={worldId}
              actorLabel={actor.label}
              linkedFrom={actor.loreLinkedFrom}
              canManage={canEdit}
              onChanged={refreshActor}
            />
            {/* Spec 106 US5: the objectives shown to them, and what they received. */}
            <ActorLogCard worldId={worldId} actorId={actor.id} />
            {/* Spec 105 (FR-022): other kinds that link here; lore is above. */}
            <LinkedFromPanel
              worldId={worldId}
              kind="ACTOR"
              id={actor.id}
              exclude={["LORE_ENTRY"]}
              emptyText="No characters, items or scenes link here yet."
            />

            {/* Owner decision 2026-09-15: GM-only, NPC-only. Whether players see
            this NPC at all. The server withholds a hidden NPC from every
            player's list and sheet; this is only the switch. */}
            {isDm && actor.isNpc ? (
              <Card
                className="grid gap-3 p-4"
                data-testid="actor-visibility-block"
              >
                <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
                  Players
                </h2>
                <label className="flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    data-testid="actor-visible-toggle"
                    checked={actor.visibleToPlayers}
                    disabled={isUpdatingVisibility}
                    onChange={(e) =>
                      void handleToggleVisibleToPlayers(e.target.checked)
                    }
                  />
                  Visible to players
                </label>
                <p className="text-sm text-muted-foreground">
                  {actor.visibleToPlayers
                    ? "Players see this NPC in the character list and can open its sheet."
                    : "Hidden: players cannot find this NPC in any list or open its sheet."}{" "}
                  A token's name follows its own setting either way.
                </p>
              </Card>
            ) : null}

            {/* Spec 105 (FR-019): who the Game Master has shown this NPC. */}
            {isDm && actor.isNpc ? (
              <RevealControl
                worldId={worldId}
                target="ACTOR"
                targetId={actor.id}
                note="Shown, a hidden NPC opens for those players and is listed among who their character has met."
              />
            ) : null}

            {/* Spec 046 FR-016: GM-only, NPC-only. A unique NPC is one creature
            wherever it stands, so its tokens are placed linked to it; any
            other NPC's tokens are copies with hit points of their own. */}
            {isDm && actor.isNpc ? (
              <Card className="grid gap-3 p-4" data-testid="actor-unique-block">
                <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
                  On the board
                </h2>
                <label className="flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    data-testid="actor-unique-toggle"
                    checked={actor.isUnique}
                    disabled={isUpdatingUnique}
                    onChange={(e) => void handleToggleUnique(e.target.checked)}
                  />
                  Unique — a named individual, placed linked to this sheet
                </label>
                <p className="text-sm text-muted-foreground">
                  {actor.isUnique
                    ? "New tokens share this NPC's hit points."
                    : "New tokens are copies, each with hit points of its own."}{" "}
                  Tokens already placed keep what they are.
                </p>
              </Card>
            ) : null}

            {/* Spec 044 FR-030b: GM-only, PC-only. Locks the holder out of
            changing this one character's portrait and token; the Game Master
            may still change them, and nothing else about the character is
            locked. */}
            {isDm && !actor.isNpc ? (
              <Card
                className="grid gap-3 p-4"
                data-testid="actor-art-lock-block"
              >
                <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
                  Look
                </h2>
                <label className="flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    data-testid="actor-art-lock-toggle"
                    checked={actor.artLocked}
                    disabled={isUpdatingArtLock}
                    onChange={(e) =>
                      void handleToggleArtLocked(e.target.checked)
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
              </Card>
            ) : null}

            {/* Spec 017 (T028, US3): GM-only, PC-only "available for claiming"
            control plus who currently has this character claimed. */}
            {isDm && !actor.isNpc ? (
              <Card className="grid gap-3 p-4" data-testid="actor-claim-block">
                <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
                  Player claiming
                </h2>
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
                        void handleToggleAvailability(e.target.checked)
                      }
                    />
                    Available for a joining player to claim
                  </label>
                )}
              </Card>
            ) : null}

            {isDm && mode === "edit" ? (
              <ActorOwnershipBlock
                actorId={actorId}
                worldId={worldId}
                world={world}
              />
            ) : null}
          </div>
        </div>
      </div>
    </>
  );
}
