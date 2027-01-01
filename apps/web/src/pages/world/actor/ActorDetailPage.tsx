import { createElement, useCallback, useEffect, useState } from "react";
import { AttestationDialog } from "@/components/legal/AttestationDialog";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import {
  Link,
  Navigate,
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { createActorShareLink, revokeActorShareLink } from "@/api/actorShares";
import { getActor, getActorAiAssisted, updateActor } from "@/api/actors";
import { ConvertActorDialog } from "@/pages/world/actors/ConvertActorDialog";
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
import { ActorGameMasterPanel } from "@/pages/world/actor/ActorGameMasterPanel";
import { CharacterHeader } from "@/pages/world/actor/CharacterHeader";
import { PassageIn } from "@/pages/world/actor/CharacterPassage";
import { readPassage } from "@/pages/world/actor/characterPassage";
import {
  characterPageOffers,
  characterPath,
} from "@/pages/world/actor/characterPage";
import {
  ImportNotice,
  readImportSummary,
} from "@/pages/world/actor/ImportNotice";
import { ModeSwitch } from "@/pages/world/actor/ModeSwitch";
import { SheetSourcePanel } from "@/pages/world/actor/SheetSourcePanel";
import { ActorRollsPanel } from "@/pages/world/actor/ActorRollsPanel";
import { ActorStatBlockPanel } from "@/pages/world/actor/ActorStatBlockPanel";
import { useWorldPageArea } from "@/layouts/world-frame/WorldFrameContext";
import { startActorAccessEventSync } from "@/engine/world/sync/actorAccess";
import { startSheetImportEventSync } from "@/engine/world/sync/sheetImport";
import { subscribeToWorldEvents } from "@/engine/world/sync/subscriptionClient";
import { DeleteActorButton } from "@/pages/world/actor/DeleteActorButton";
import { ImportHistory } from "@/pages/world/actor/import/ImportHistory";
import { PackActorSheet } from "@/pages/world/actor/PackActorSheet";
import { SystemChecksPanel } from "@/pages/world/actor/SystemChecksPanel";
import { resolvePanel } from "@/panels/systemPanels";
import { resolveActorSheet } from "@/pages/world/actor/systemActorSheets";
import type { WorldActorRecord } from "@/types/actor";
import type { WorldRecord } from "@/types/world";
import { AffiliationField } from "@/pages/world/actors/AffiliationField";
import { ActorBelongingFacts } from "./ActorBelongingFacts";
import { useActorBelonging } from "./useActorBelonging";
import { DescriptionEditor } from "@/pages/world/links/DescriptionEditor";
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
  const belonging = useActorBelonging(worldId, actorId, mode);
  const [converting, setConverting] = useState(false);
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

  // Spec 105 US1, spec 132: every actor's page belongs to Actors.
  useWorldPageArea("actors");

  // Spec 120: what the review left for this page: the counts of an upload
  // just accepted (FR-019), and a replaced character's passage (FR-029).
  // Read once, then taken out of the history entry, so a reload or the
  // back button does not say it again.
  const location = useLocation();
  const [said, setSaid] = useState(() => ({
    imported: readImportSummary(location.state),
    passage: readPassage(location.state),
  }));
  const { imported, passage } = said;
  const hadState = location.state !== null && location.state !== undefined;
  useEffect(() => {
    if (hadState) {
      navigate(`${location.pathname}${location.search}`, {
        replace: true,
        state: null,
      });
    }
  }, [hadState, navigate, location.pathname, location.search]);
  const dismissNotice = useCallback(
    () => setSaid((was) => ({ ...was, imported: null })),
    [],
  );
  const endPassage = useCallback(
    () => setSaid((was) => ({ ...was, passage: null })),
    [],
  );

  if (isLoading) {
    return (
      <>
        {/* Spec 120: a replaced character's page starts in the dark the
            review left it in, rather than flashing the loader first. */}
        {passage ? (
          <div
            className="fixed inset-0 z-[10000] bg-black motion-reduce:bg-background"
            aria-hidden
          />
        ) : null}
        <Loader fullScreen label="Loading actor" />
      </>
    );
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

  // Spec 120: what this page offers this caller, from the server's answer.
  const offers = characterPageOffers({
    mode,
    permission: actor.myPermissionLevel,
    isGm: isDm,
  });
  const canEdit = offers.modeSwitch;
  /** Spec 044 FR-030: this caller is the player holding the character. */
  const heldByMe = !!user && actor.claimedBy?.userId === user.id;
  /** Spec 132 US6: the Game Master, or the player of this character. */
  const setsBelonging =
    belonging.now !== null && (isDm || (heldByMe && !actor.isNpc));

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
      const updated = await updateActor({ actorId, label, description });
      setActor(updated);
      await belonging.save();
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

  const viewPath = characterPath(worldId, actorId, "view", fromPlayers);

  const sheet = (() => {
    // Spec 032: the system's own sheet where its pack ships one, the
    // declared sheet otherwise; `resolveActorSheet` finds it, so nothing
    // here names a game system. `createElement` with a lowercase local:
    // a component chosen at render time from a registry keyed by a string
    // is what `react-hooks/static-components` exists to catch.
    const contributed = resolveActorSheet(actor.gameSystemId);
    return contributed ? (
      createElement(contributed, {
        // Prefixed: siblings below also remount on `sheetVersion`.
        key: `sheet-${sheetVersion}`,
        actor,
        canEdit: offers.editable,
      })
    ) : (
      <PackActorSheet key={`sheet-${sheetVersion}`} actorId={actorId} />
    );
  })();

  const npcPanel = actor.isNpc
    ? (() => {
        // Whatever this actor's system contributes to an NPC's page (spec
        // 020's shop is one); the panel decides what each viewer sees.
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
    : null;

  return (
    // Spec 105 US1: inside the world's frame, whose `WorldAppearance` gives
    // the sheet the world's chosen pack (spec 032).
    <>
      <SEO
        title={`${actor.label} — ${mode === "edit" ? "Edit" : "View"}`}
        description="Actor detail"
        noindex
      />
      {passage ? <PassageIn name={passage.to} onDone={endPassage} /> : null}
      {/* Spec 120 FR-006: a header; then a rail (who the character is, the
          Sheet panel while editing, the sheet's history, the Game Master's
          switches) beside a main column (the sheet, what the character
          carries and knows, and what links to them). One column below
          `lg`, rail first. The main column is a size container: the system
          sheet and the panel pairs lay out by its width, not the window's. */}
      <div
        className="grid w-full min-w-0 gap-6"
        data-testid="actor-view"
        data-mode={mode}
      >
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

        <CharacterHeader
          actor={actor}
          aiAssisted={aiAssisted}
          modeSwitch={
            offers.modeSwitch ? (
              <ModeSwitch
                worldId={worldId}
                actorId={actorId}
                mode={mode}
                fromPlayers={fromPlayers}
              />
            ) : null
          }
          actions={
            <>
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
              {offers.delete ? (
                <DeleteActorButton worldId={worldId} actor={actor} />
              ) : null}
            </>
          }
        />

        {imported && !passage ? (
          <ImportNotice summary={imported} onDismiss={dismissNotice} />
        ) : null}

        {status && mode === "view" ? (
          <StatusBadge variant="danger">{status}</StatusBadge>
        ) : null}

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
            className="grid min-w-0 content-start gap-6"
            data-testid="actor-view-column-a"
          >
            {/* Owner, 2026-09-15: the portrait and token, on the page where
                the character lives. Who may change them is the server's
                answer (`myMayChangeImagery`, spec 044 B6); everyone else
                sees the pictures without the controls. */}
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

            <Card className="grid min-w-0 gap-4 p-4" data-testid="actor-about">
              {offers.editable ? (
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
                  {setsBelonging ? (
                    <div className="grid items-start gap-4 sm:grid-cols-2">
                      {(["HOME", "FACTION"] as const).map((kind) => (
                        <AffiliationField
                          key={kind}
                          worldId={worldId}
                          kind={kind}
                          draft={belonging.drafts[kind]}
                          onDraft={(draft) => belonging.setDraft(kind, draft)}
                          disabled={isSaving}
                        />
                      ))}
                    </div>
                  ) : (
                    <ActorBelongingFacts
                      worldId={worldId}
                      belonging={belonging.now}
                    />
                  )}
                  <div className="flex flex-wrap items-center gap-3 text-sm">
                    <span data-testid="actor-kind">
                      {actor.isNpc
                        ? "This is an NPC."
                        : "This is a player character."}
                    </span>
                    {isDm ? (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => setConverting(true)}
                        data-testid="actor-convert"
                      >
                        {actor.isNpc
                          ? "Turn into a player character"
                          : "Turn into an NPC"}
                      </Button>
                    ) : null}
                  </div>
                  {converting ? (
                    <ConvertActorDialog
                      actor={{
                        actorId: actor.id,
                        label: actor.label,
                        isNpc: actor.isNpc,
                      }}
                      onClose={() => setConverting(false)}
                      onConverted={() => void refreshActor()}
                    />
                  ) : null}
                  <div className="flex flex-wrap gap-3">
                    <Button
                      onClick={() => void handleSave()}
                      disabled={isSaving}
                    >
                      {isSaving ? "Saving..." : "Save"}
                    </Button>
                    <Button variant="ghost" onClick={() => navigate(viewPath)}>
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
                <>
                  <ActorBelongingFacts
                    worldId={worldId}
                    belonging={belonging.now}
                  />
                  <ActorDescriptionText
                    worldId={worldId}
                    actorId={actor.id}
                    text={actor.description}
                    className="max-w-prose"
                  />
                </>
              )}
            </Card>

            {/* Spec 120 FR-014: edit mode's Sheet panel; Upload sheet and the
                D&D Beyond link live here, not in view mode (FR-017). */}
            {offers.sheetPanel ? (
              <SheetSourcePanel worldId={worldId} actor={actor} />
            ) : null}

            {/* Spec 048 US5: the sheets brought onto this character, in both
                modes (FR-020). Remounts on an import or a rollback. */}
            <ImportHistory
              key={`history-${sheetVersion}`}
              actorId={actorId}
              isGm={isDm}
            />

            {offers.gmPanel ? (
              <ActorGameMasterPanel
                worldId={worldId}
                world={world}
                actor={actor}
                mode={mode}
                onActor={setActor}
                onStatus={setStatus}
              />
            ) : null}
          </div>

          <div
            className="@container grid min-w-0 content-start gap-6"
            data-testid="actor-view-column-b"
          >
            {sheet}

            {/* GM-only, NPC-only: put one of the system's stat blocks on
                this creature. Renders nothing for a system that ships none. */}
            {isDm && actor.isNpc && offers.editable ? (
              <ActorStatBlockPanel
                actor={actor}
                onApplied={() => setSheetVersion((version) => version + 1)}
              />
            ) : null}

            {/* Spec 036 US3b: rolling a check from the sheet. Nothing at all
                for a system that declares none (FR-037). */}
            <SystemChecksPanel worldId={worldId} actorId={actorId} />

            {/* What the character carries and knows, side by side once the
                column is wide enough for both. `canManage` is the actor's
                own permission (spec 025 FR-022), in both modes. */}
            <div className="grid min-w-0 items-start gap-6 @5xl:grid-cols-2">
              <ActorInventoryPanel
                key={`inventory-${sheetVersion}`}
                actorId={actorId}
                worldId={worldId}
                canManage={canEdit}
              />
              <ActorAbilitiesPanel
                key={`abilities-${sheetVersion}`}
                actorId={actorId}
                worldId={worldId}
                gameSystemId={actor.gameSystemId}
                canManage={canEdit}
              />
            </div>

            {npcPanel}

            {/* Spec 081 US2: the character's rolls, for whoever may play them. */}
            {canEdit ? (
              <ActorRollsPanel worldId={worldId} actor={actor} isGm={isDm} />
            ) : null}

            <div className="grid min-w-0 items-start gap-6 @5xl:grid-cols-2">
              {/* Spec 012 / 031: lore that references this actor, and the
                  place to write or attach one. */}
              <ActorLorePanel
                worldId={worldId}
                actorLabel={actor.label}
                linkedFrom={actor.loreLinkedFrom}
                canManage={canEdit}
                onChanged={refreshActor}
              />
              <div className="grid min-w-0 content-start gap-6">
                {/* Spec 106 US5: the objectives shown to them, and what
                    they received. */}
                <ActorLogCard worldId={worldId} actorId={actor.id} />
                {/* Spec 105 (FR-022): other kinds that link here. */}
                <LinkedFromPanel
                  worldId={worldId}
                  kind="ACTOR"
                  id={actor.id}
                  exclude={["LORE_ENTRY"]}
                  emptyText="No characters, items or scenes link here yet."
                />
              </div>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
