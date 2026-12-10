import { useEffect, useState } from "react";
import { AttestationDialog } from "@/components/legal/AttestationDialog";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { Link, Navigate, useNavigate, useParams } from "react-router-dom";
import {
  deleteAbility,
  getAbility,
  setAbilityGmOnly,
  updateAbility,
} from "@/api/abilities";
import {
  createAbilityShareLink,
  revokeAbilityShareLink,
} from "@/api/abilityShares";
import { getWorld } from "@/api/world";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { Textarea } from "@thunderforge/ui/textarea.tsx";
import { ModeratedContentBanner } from "@/components/world/ModeratedContentBanner";
import { useWorldRole } from "@/hooks/useWorldRole";
import { AbilityEffectEditor } from "@/pages/world/ability/AbilityEffectEditor";
import { AttackFieldsEditor } from "@/pages/world/ability/AttackFieldsEditor";
import { AbilityOwnershipBlock } from "@/pages/world/ability/AbilityOwnershipBlock";
import type {
  AbilityClassification,
  WorldAbilityRecord,
} from "@/types/ability";
import type { WorldRecord } from "@/types/world";
import {
  atStart,
  DEFAULT_VOCABULARY,
  getAbilityVocabulary,
  inSentence,
  labelFor,
  type AbilityVocabulary,
} from "@/abilities/vocabulary";
import { playRefusalText } from "@/api/notAdopted";

export interface AbilityDetailPageProps {
  mode: "view" | "edit";
}

/**
 * Spec 025 (T029): the ability view/edit route, mirroring `ItemDetailPage`.
 * One component serves both modes; the router supplies `mode`.
 *
 * Notable differences from the item version:
 *   * classification renders and edits through the system's facet labels
 *     (FR-012);
 *   * a DM-only GM-only toggle (FR-024c) with a visible badge (FR-024d) —
 *     deliberately separate from the Save form, because visibility is DM-gated
 *     while editing only needs Editor;
 *   * the effect editor is gated on `canEdit` — unlike the item version,
 *     which renders it for VIEWERs in view mode.
 *
 * Share controls arrive with US6, which is gated on the DMCA determination.
 */
export default function AbilityDetailPage({ mode }: AbilityDetailPageProps) {
  const { id: worldId = "", abilityId = "" } = useParams();
  const navigate = useNavigate();

  const [world, setWorld] = useState<WorldRecord | null>(null);
  const [ability, setAbility] = useState<WorldAbilityRecord | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [classification, setClassification] =
    useState<AbilityClassification>("SPELL");
  const [status, setStatus] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [isDeleting, setIsDeleting] = useState(false);
  const [isTogglingVisibility, setIsTogglingVisibility] = useState(false);
  // Kept with the system it was fetched for, so the facets in force are
  // derived during render rather than reset from inside the effect below.
  // Spec 033: one assembled answer to what this world calls its abilities,
  // from the server, so every surface agrees (FR-006). `DEFAULT_VOCABULARY`
  // until it arrives and if it never does — every lookup is total.
  const [vocabulary, setVocabulary] =
    useState<AbilityVocabulary>(DEFAULT_VOCABULARY);
  const [shareLink, setShareLink] = useState<string | null>(null);
  const [shareLinkId, setShareLinkId] = useState<string | null>(null);
  const [isSharing, setIsSharing] = useState(false);
  /**
   * Spec 039 FR-001: this path published a ability — readable without
   * an account since ADR-071 — having asked the person nothing. The Share
   * button now opens the agreement rather than minting a link.
   */
  const [askingToShare, setAskingToShare] = useState(false);

  const { isGm: isDm } = useWorldRole(worldId, world);

  // Reset during render rather than at the top of the effect below: this
  // is state derived from the arguments, and doing it in the effect commits
  // one render pairing the new key with the previous key's data.
  useResetOnChange(`${worldId}|${abilityId}`, () => {
    setIsLoading(true);
    setLoadError(null);
  });

  useEffect(() => {
    let active = true;

    Promise.all([getWorld(worldId), getAbility(abilityId)])
      .then(([worldResponse, abilityResponse]) => {
        if (!active) {
          return;
        }
        setWorld(worldResponse);
        setAbility(abilityResponse);
        setName(abilityResponse.name);
        setDescription(abilityResponse.description ?? "");
        setClassification(abilityResponse.classification);
      })
      .catch((err) => {
        if (active) {
          // FR-025: a GM-only ability errors identically to a nonexistent one,
          // so this message must not try to distinguish them.
          setLoadError(
            err instanceof Error ? err.message : "Failed to load ability",
          );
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
  }, [worldId, abilityId]);

  const gameSystemId = world?.gameSystemId;

  useEffect(() => {
    let active = true;
    getAbilityVocabulary(worldId)
      .then((assembled) => {
        if (active) setVocabulary(assembled);
      })
      .catch(() => {
        if (active) setVocabulary(DEFAULT_VOCABULARY);
      });
    return () => {
      active = false;
    };
  }, [worldId, gameSystemId]);

  if (isLoading) {
    return <Loader fullScreen label="Loading ability" />;
  }

  if (!ability) {
    return (
      <Container className="grid max-w-2xl gap-4 py-10">
        <Card className="grid gap-3 p-6" data-testid="ability-not-found">
          <h1 className="text-lg font-semibold">Ability not found</h1>
          <p className="text-sm text-muted-foreground">
            {loadError ??
              "This ability does not exist, or you do not have access to it."}
          </p>
          <Button
            variant="secondary"
            className="justify-self-start"
            onClick={() =>
              navigate(`/world/${worldId}/compendium?tab=abilities`)
            }
          >
            Back to Compendium
          </Button>
        </Card>
      </Container>
    );
  }

  const canEdit = ability.myPermissionLevel !== "VIEWER";

  // Client-side convenience only — the server re-enforces on every mutation.
  if (mode === "edit" && !canEdit) {
    return (
      <Navigate to={`/world/${worldId}/ability/${abilityId}/view`} replace />
    );
  }

  if (ability.moderated) {
    return (
      <Container className="grid max-w-2xl gap-4 py-10">
        <ModeratedContentBanner
          caseId={ability.moderationCaseId}
          isOwner={ability.myPermissionLevel === "OWNER"}
        />
      </Container>
    );
  }

  const classificationLabel = labelFor(vocabulary, ability.classification);

  /**
   * The word this page's fields and messages use for what is being edited.
   *
   * Taken from the `classification` *being edited* rather than the one
   * stored, so that re-typing a Scroll to a Knack relabels the form to match
   * what Save is about to write (FR-038's deliberate re-typing, said out
   * loud). In view mode the two are the same value.
   *
   * `labelFor` falls back to the raw stored identity for a type this system
   * does not recognise, which is FR-035 and is right here: an ability
   * authored elsewhere should say what it was authored as.
   */
  const editingLabel = labelFor(vocabulary, classification);

  const handleSave = async () => {
    setIsSaving(true);
    setStatus(null);
    try {
      const updated = await updateAbility({
        abilityId,
        name: name.trim() || ability.name,
        description: description.trim() || null,
        classification,
        // Blank the field explicitly rather than relying on a null, which
        // is indistinguishable from "omitted" over the wire.
        clearDescription: description.trim() === "",
      });
      setAbility(updated);
      setStatus("Saved.");
    } catch (err) {
      setStatus(
        err instanceof Error
          ? err.message
          : `Failed to save this ${inSentence(editingLabel)}`,
      );
    } finally {
      setIsSaving(false);
    }
  };

  const handleDelete = async () => {
    setIsDeleting(true);
    setStatus(null);
    try {
      await deleteAbility(abilityId);
      navigate(`/world/${worldId}/compendium?tab=abilities`);
    } catch (err) {
      setStatus(
        err instanceof Error
          ? err.message
          : `Failed to delete this ${inSentence(editingLabel)}`,
      );
      setIsDeleting(false);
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
      const link = await createAbilityShareLink(abilityId, termsVersionId);
      const url = `${window.location.origin}/shared/ability/${link.shareCode}`;
      setShareLink(url);
      setShareLinkId(link.id);
      await navigator.clipboard.writeText(url).catch(() => {});
    } catch (err) {
      setStatus(playRefusalText(err, "Failed to create share link"));
    } finally {
      setIsSharing(false);
    }
  };

  const handleRevokeShare = async () => {
    if (!shareLinkId) {
      return;
    }
    setIsSharing(true);
    setStatus(null);
    try {
      await revokeAbilityShareLink(shareLinkId);
      setShareLink(null);
      setShareLinkId(null);
      setStatus("Share link revoked.");
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to revoke share link",
      );
    } finally {
      setIsSharing(false);
    }
  };

  const handleToggleGmOnly = async () => {
    setIsTogglingVisibility(true);
    setStatus(null);
    try {
      const updated = await setAbilityGmOnly(abilityId, !ability.gmOnly);
      setAbility(updated);
      setStatus(
        updated.gmOnly ? "Hidden from players." : "Visible to players.",
      );
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to change visibility",
      );
    } finally {
      setIsTogglingVisibility(false);
    }
  };

  return (
    <>
      <SEO
        title={`${ability.name} — ${mode === "edit" ? "Edit" : "View"}`}
        description={`${classificationLabel} detail`}
        noindex
      />
      <Container className="grid max-w-2xl gap-6 py-10">
        <Button
          variant="ghost"
          size="sm"
          icon="arrow-left"
          className="justify-self-start"
          onClick={() => navigate(`/world/${worldId}/compendium?tab=abilities`)}
        >
          Back to Compendium
        </Button>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              {classificationLabel}
            </p>
            <h1 className="text-2xl font-semibold">
              {ability.name}
              {ability.gmOnly ? (
                <span
                  className="ml-2 rounded bg-muted px-2 py-0.5 align-middle text-xs font-normal text-muted-foreground"
                  data-testid="ability-gm-only-badge"
                  title="Hidden from players"
                >
                  GM-only
                </span>
              ) : null}
            </h1>
          </div>
          <div className="flex gap-2">
            {canEdit && mode === "view" ? (
              <Button
                variant="secondary"
                onClick={() =>
                  navigate(`/world/${worldId}/ability/${abilityId}/edit`)
                }
                data-testid="ability-edit-button"
              >
                Edit
              </Button>
            ) : null}
            {/* FR-024c: DM-only. Ability-level Owner is deliberately not
                sufficient, so this is gated on isDm, not canEdit. */}
            {isDm ? (
              <Button
                variant="secondary"
                onClick={() => void handleToggleGmOnly()}
                disabled={isTogglingVisibility}
                data-testid="ability-gm-only-toggle"
              >
                {ability.gmOnly ? "Reveal to players" : "Make GM-only"}
              </Button>
            ) : null}
            {/* FR-032: Owner-level only. ADR-049: sharing is an explicit act —
                nothing leaves the world unless someone clicks this. */}
            {ability.myPermissionLevel === "OWNER" ? (
              <Button
                variant="secondary"
                onClick={() => setAskingToShare(true)}
                disabled={isSharing}
                data-testid="ability-share-button"
              >
                Share
              </Button>
            ) : null}
            {mode === "edit" && ability.myPermissionLevel === "OWNER" ? (
              <Button
                variant="danger"
                onClick={() => void handleDelete()}
                disabled={isDeleting}
                data-testid="ability-delete-button"
              >
                Delete
              </Button>
            ) : null}
          </div>
        </div>

        {askingToShare && !shareLink ? (
          <AttestationDialog
            publishing="ability"
            busy={isSharing}
            onAgree={(termsVersionId) => void handleShare(termsVersionId)}
            onCancel={() => setAskingToShare(false)}
          />
        ) : null}

        {shareLink ? (
          <Card className="grid gap-2 p-5">
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Share link
            </p>
            <p className="text-xs text-muted-foreground">
              Anyone with this link can view this{" "}
              {inSentence(classificationLabel)} and copy it into a world they
              run. It is not listed or discoverable anywhere — revoke it to stop
              it working.
            </p>
            <Input
              readOnly
              value={shareLink}
              data-testid="ability-share-link-input"
            />
            <Button
              variant="ghost"
              size="sm"
              className="justify-self-start"
              onClick={() => void handleRevokeShare()}
              disabled={isSharing}
              data-testid="ability-share-revoke"
            >
              Revoke
            </Button>
          </Card>
        ) : null}

        <Card className="grid gap-4 p-5">
          {mode === "edit" ? (
            <>
              <Field
                label={`${atStart(editingLabel)} name`}
                htmlFor="ability-name"
              >
                <Input
                  id="ability-name"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  disabled={isSaving}
                  data-testid="ability-name-input"
                />
              </Field>
              <Field
                label={`${atStart(vocabulary.umbrella.label)} type`}
                htmlFor="ability-classification"
              >
                <select
                  id="ability-classification"
                  className="w-full rounded-md border border-border bg-background px-2 py-2 text-sm"
                  value={classification}
                  onChange={(event) =>
                    setClassification(
                      event.target.value as AbilityClassification,
                    )
                  }
                  disabled={isSaving}
                  data-testid="ability-classification-select"
                >
                  {/* The world's own types, in the system's words and order.
                   * Filtered to built-ins while the wire type is still an
                   * enum; Increment D lifts that with the CHECK constraint. */}
                  {/* Every type this world recognises (FR-011), which is what
                   * makes FR-038's deliberate re-typing possible: a GM moves
                   * an ability to a type the current system knows, and only
                   * because they asked. */}
                  {vocabulary.types.map((kind) => (
                    <option key={kind.id} value={kind.id}>
                      {kind.label}
                    </option>
                  ))}
                </select>
              </Field>
              <Field
                label={`${atStart(editingLabel)} description`}
                htmlFor="ability-description"
              >
                <Textarea
                  id="ability-description"
                  rows={4}
                  value={description}
                  onChange={(event) => setDescription(event.target.value)}
                  disabled={isSaving}
                  data-testid="ability-description-input"
                />
              </Field>
              <div className="flex items-center gap-3">
                <Button
                  onClick={() => void handleSave()}
                  disabled={isSaving}
                  data-testid="ability-save-button"
                >
                  Save
                </Button>
                <Button
                  variant="ghost"
                  onClick={() =>
                    navigate(`/world/${worldId}/ability/${abilityId}/view`)
                  }
                  disabled={isSaving}
                >
                  Cancel
                </Button>
                {status ? <StatusBadge>{status}</StatusBadge> : null}
              </div>
            </>
          ) : (
            <>
              <p
                className="text-sm whitespace-pre-wrap"
                data-testid="ability-description"
              >
                {ability.description || (
                  <span className="text-muted-foreground italic">
                    No description.
                  </span>
                )}
              </p>
              {status ? <StatusBadge>{status}</StatusBadge> : null}
            </>
          )}
        </Card>

        {/* FR-026: DM-only, and edit-mode only — mirrors ItemDetailPage. The
            server rejects a non-DM regardless of this gate. */}
        {isDm && mode === "edit" ? (
          <AbilityOwnershipBlock
            abilityId={abilityId}
            worldId={worldId}
            world={world}
          />
        ) : null}

        {ability.linkedFromLore.length > 0 ? (
          <Card
            className="grid gap-2 p-5"
            data-testid="ability-lore-linked-from"
          >
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Linked from (lore)
            </p>
            <ul className="grid gap-1 text-sm">
              {ability.linkedFromLore.map((entry) => (
                <li key={entry.id}>
                  <Link
                    to={`/world/${worldId}/lore/${entry.slug}/view`}
                    className="text-primary hover:underline"
                  >
                    {entry.title}
                  </Link>
                </li>
              ))}
            </ul>
          </Card>
        ) : null}

        <AbilityEffectEditor
          abilityId={abilityId}
          effects={ability.effects}
          canEdit={canEdit}
          onChanged={(effects) => setAbility({ ...ability, effects })}
        />

        <AttackFieldsEditor
          worldId={worldId}
          owner={{ kind: "ability", id: abilityId }}
          canEdit={canEdit}
        />
      </Container>
    </>
  );
}
