import { useEffect, useState } from "react";
import { AttackFieldsEditor } from "@/pages/world/ability/AttackFieldsEditor";
import { RulesEditor } from "@/pages/world/ability/RulesEditor";
import { AttestationDialog } from "@/components/legal/AttestationDialog";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { Link, Navigate, useNavigate, useParams } from "react-router-dom";
import { createItemShareLink, revokeItemShareLink } from "@/api/itemShares";
import { deleteItem, getItem, updateItem } from "@/api/items";
import { getWorld } from "@/api/world";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { ModeratedContentBanner } from "@/components/world/ModeratedContentBanner";
import { useWorldRole } from "@/hooks/useWorldRole";
import { ItemEffectEditor } from "@/pages/world/item/ItemEffectEditor";
import {
  getItemAbilities,
  type ItemAbilityEntryRecord,
} from "@/api/itemAbilities";
import {
  DEFAULT_VOCABULARY,
  getAbilityVocabulary,
  typeFor,
  type AbilityVocabulary,
} from "@/abilities/vocabulary";
import { ItemOwnershipBlock } from "@/pages/world/item/ItemOwnershipBlock";
import { ItemReceipts } from "@/pages/world/item/ItemReceipts";
import type { WorldItemRecord } from "@/types/item";
import type { WorldRecord } from "@/types/world";
import { playRefusalText } from "@/api/notAdopted";
import { LinkedFromPanel } from "@/pages/world/links/LinkedFromPanel";
import { DescriptionText } from "@/pages/world/links/DescriptionText";
import { DescriptionEditor } from "@/pages/world/links/DescriptionEditor";
import { AiAssistedTag } from "@thunderforge/ui/ai-assisted-tag.tsx";

export interface ItemDetailPageProps {
  mode: "view" | "edit";
}

/**
 * Spec 013 (T028, User Story 1): `/world/:id/item/:itemId/view` and
 * `.../edit` — dedicated, linkable item detail routes, mirrors
 * ActorDetailPage.tsx. View mode is available to anyone with at least
 * Viewer access (default, FR-008); edit mode requires Editor-or-Owner
 * `myPermissionLevel` (server-enforced regardless of this client-side
 * redirect, per Principle III). DM viewers additionally see the
 * ownership block (FR-003) and a "Share" action (US5, Owner-level only).
 */
export default function ItemDetailPage({ mode }: ItemDetailPageProps) {
  const { id: worldId = "", itemId = "" } = useParams();
  const navigate = useNavigate();
  const [world, setWorld] = useState<WorldRecord | null>(null);
  const [item, setItem] = useState<WorldItemRecord | null>(null);
  /** The abilities this item carries, and the words its system uses for them. */
  const [itemAbilities, setItemAbilities] = useState<ItemAbilityEntryRecord[]>(
    [],
  );
  const [vocabulary, setVocabulary] =
    useState<AbilityVocabulary>(DEFAULT_VOCABULARY);
  const [isLoading, setIsLoading] = useState(true);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [isDeleting, setIsDeleting] = useState(false);
  const [shareLink, setShareLink] = useState<string | null>(null);
  const [shareLinkId, setShareLinkId] = useState<string | null>(null);
  const [isSharing, setIsSharing] = useState(false);
  /**
   * Spec 039 FR-001: this path published a item — readable without
   * an account since ADR-071 — having asked the person nothing. The Share
   * button now opens the agreement rather than minting a link.
   */
  const [askingToShare, setAskingToShare] = useState(false);
  const [isRevoking, setIsRevoking] = useState(false);
  const { isGm: isDm } = useWorldRole(worldId, world);

  // Reset during render rather than at the top of the effect below: this
  // is state derived from the arguments, and doing it in the effect commits
  // one render pairing the new key with the previous key's data.
  useResetOnChange(`${worldId}|${itemId}`, () => {
    setIsLoading(true);
  });

  useEffect(() => {
    let live = true;
    // Both in one place: an item's abilities and the words for their types are
    // one question on this page, and fetching them apart would let the list
    // render before it can name what is in it.
    void Promise.all([
      getItemAbilities(itemId).catch(() => []),
      getAbilityVocabulary(worldId).catch(() => DEFAULT_VOCABULARY),
    ]).then(([entries, assembled]) => {
      if (!live) return;
      setItemAbilities(entries);
      setVocabulary(assembled);
    });
    return () => {
      live = false;
    };
  }, [itemId, worldId]);

  useEffect(() => {
    let active = true;

    Promise.all([getWorld(worldId), getItem(itemId)])
      .then(([worldResult, itemResult]) => {
        if (!active) {
          return;
        }
        setWorld(worldResult);
        setItem(itemResult);
        if (itemResult) {
          setName(itemResult.name);
          setDescription(itemResult.description ?? "");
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
  }, [worldId, itemId]);

  if (isLoading) {
    return <Loader fullScreen label="Loading item" />;
  }

  if (!item) {
    return (
      <Container>
        <main className="grid min-h-[60vh] place-items-center py-16">
          <Card className="grid gap-3 p-6 text-center">
            <h1 className="text-xl font-semibold">Item not found</h1>
            <p className="text-muted-foreground">
              This item doesn't exist or you don't have access to it.
            </p>
            <Link
              to={`/world/${worldId}/compendium`}
              className="text-primary hover:underline"
            >
              Back to Compendium
            </Link>
          </Card>
        </main>
      </Container>
    );
  }

  // A Viewer-only caller reaching /edit is redirected to /view — the
  // server independently rejects the mutation regardless (Principle III).
  if (mode === "edit" && item.myPermissionLevel === "VIEWER") {
    return <Navigate to={`/world/${worldId}/item/${itemId}/view`} replace />;
  }

  if (item.moderated) {
    return (
      <>
        <SEO title="Item unavailable" description="Item detail" noindex />
        <Container className="grid max-w-2xl gap-6 py-10">
          <Button
            variant="ghost"
            size="sm"
            icon="arrow-left"
            className="justify-self-start"
            onClick={() => navigate(`/world/${worldId}/compendium`)}
          >
            Back to Compendium
          </Button>
          <ModeratedContentBanner
            caseId={item.moderationCaseId}
            isOwner={item.myPermissionLevel === "OWNER"}
          />
        </Container>
      </>
    );
  }

  const canEdit = item.myPermissionLevel !== "VIEWER";
  const canShare = item.myPermissionLevel === "OWNER";

  const handleSave = async () => {
    setIsSaving(true);
    setStatus(null);
    try {
      const updated = await updateItem({ itemId, name, description });
      setItem(updated);
      setStatus("Saved.");
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Failed to save item");
    } finally {
      setIsSaving(false);
    }
  };

  const handleDelete = async () => {
    setIsDeleting(true);
    setStatus(null);
    try {
      await deleteItem(itemId);
      navigate(`/world/${worldId}/compendium`);
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Failed to delete item");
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
      const link = await createItemShareLink(itemId, termsVersionId);
      const url = `${window.location.origin}/shared/item/${link.shareCode}`;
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
    setIsRevoking(true);
    setStatus(null);
    try {
      await revokeItemShareLink(shareLinkId);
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
    <>
      <SEO
        title={`${item.name} — ${mode === "edit" ? "Edit" : "View"}`}
        description="Item detail"
        noindex
      />
      <Container className="grid max-w-2xl gap-6 py-10">
        <Button
          variant="ghost"
          size="sm"
          icon="arrow-left"
          className="justify-self-start"
          onClick={() => navigate(`/world/${worldId}/compendium`)}
        >
          Back to Compendium
        </Button>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Item
            </p>
            <h1 className="text-2xl font-semibold">{item.name}</h1>
            {item.aiAssisted ? (
              <AiAssistedTag tag={item.aiAssisted} className="mt-1" />
            ) : null}
          </div>
          {/* Share/Copy controls (US5) */}
          <div className="flex gap-2">
            {canEdit && mode === "view" ? (
              <Button
                variant="secondary"
                onClick={() =>
                  navigate(`/world/${worldId}/item/${itemId}/edit`)
                }
              >
                Edit
              </Button>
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
            {mode === "edit" && item.myPermissionLevel === "OWNER" ? (
              <Button
                variant="danger"
                onClick={() => void handleDelete()}
                disabled={isDeleting}
              >
                {isDeleting ? "Deleting..." : "Delete"}
              </Button>
            ) : null}
          </div>
        </div>

        {askingToShare && !shareLink ? (
          <AttestationDialog
            publishing="item"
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
            <Input
              readOnly
              value={shareLink}
              data-testid="item-share-link-input"
            />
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

        <Card className="grid gap-4 p-6">
          {mode === "edit" ? (
            <>
              <Field label="Name" htmlFor="item-name">
                <Input
                  id="item-name"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
              <div className="grid gap-1.5">
                <span className="text-sm font-medium">Description</span>
                <DescriptionEditor
                  worldId={worldId}
                  value={description}
                  onChange={setDescription}
                  testId="item-description-editor"
                />
              </div>
              <div className="flex gap-3">
                <Button onClick={() => void handleSave()} disabled={isSaving}>
                  {isSaving ? "Saving..." : "Save"}
                </Button>
                <Button
                  variant="ghost"
                  onClick={() =>
                    navigate(`/world/${worldId}/item/${itemId}/view`)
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
              <DescriptionText
                text={item.description}
                html={item.descriptionHtml}
                testId="item-description-text"
              />
            </div>
          )}
        </Card>

        <ItemEffectEditor
          itemId={itemId}
          effects={item.effects}
          onChanged={(effects) =>
            setItem((current) => (current ? { ...current, effects } : current))
          }
        />

        <AttackFieldsEditor
          worldId={worldId}
          owner={{ kind: "item", id: itemId }}
          canEdit={canEdit}
        />

        <RulesEditor
          worldId={worldId}
          owner={{ kind: "item", id: itemId }}
          canEdit={canEdit}
          isGm={isDm}
        />

        {/*
         * FR-020: abilities this item carries, listed *with* its mechanical
         * effects above and each identified as what it is.
         *
         * Beside them rather than merged into them. An effect is a rule the
         * resolution layer consumes; an ability is named, described,
         * permissioned, shareable content. Collapsing the two would either
         * strip abilities of everything that makes them abilities or promote
         * every numeric modifier into compendium content. They are reconciled
         * here, where a Game Master actually meets the confusion.
         */}
        {itemAbilities.length > 0 ? (
          <Card className="grid gap-2 p-4" data-testid="item-abilities">
            <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
              {vocabulary.umbrella.pluralLabel}
            </h2>
            <ul className="grid gap-1 text-sm">
              {itemAbilities.map((entry) => {
                const kind = entry.classification
                  ? typeFor(vocabulary, entry.classification)
                  : null;
                return (
                  <li
                    key={entry.id}
                    data-testid={`item-ability-${entry.id}`}
                    className="flex flex-wrap items-baseline gap-2"
                  >
                    {entry.abilityId ? (
                      <Link
                        to={`/world/${worldId}/ability/${entry.abilityId}/view`}
                        className="font-medium underline-offset-2 hover:underline"
                      >
                        {entry.abilityName}
                      </Link>
                    ) : (
                      // Tombstone: the ability was deleted, the row and its
                      // name snapshot survive so the item does not lose a line.
                      <span className="font-medium text-muted-foreground">
                        {entry.abilityName} (deleted)
                      </span>
                    )}
                    {entry.classification ? (
                      <span className="text-xs text-muted-foreground">
                        {kind?.label ?? entry.classification}
                        {kind?.grade && entry.grade !== null
                          ? ` · ${kind.grade.label} ${entry.grade}`
                          : ""}
                      </span>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </Card>
        ) : null}

        {isDm && mode === "edit" ? (
          <ItemOwnershipBlock itemId={itemId} worldId={worldId} world={world} />
        ) : null}

        {/* Spec 106 (US6): who received it, and how. */}
        {mode === "view" ? <ItemReceipts itemId={itemId} /> : null}

        {/* Spec 105 (US5): who carries it, as far as the reader may see. */}
        {item.carriedBy && item.carriedBy.length > 0 ? (
          <Card className="grid gap-2 p-4" data-testid="item-carried-by">
            <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
              Carried by
            </h2>
            <ul className="grid gap-1">
              {item.carriedBy.map((holder) => (
                <li key={holder.id}>
                  <Link
                    to={holder.href}
                    className="text-sm text-primary hover:underline"
                  >
                    {holder.title}
                  </Link>
                </li>
              ))}
            </ul>
          </Card>
        ) : null}

        {/* Spec 013 (FR-016), spec 105 (FR-022): what links to this item. */}
        <LinkedFromPanel
          worldId={worldId}
          kind="ITEM"
          id={itemId}
          testId="item-lore-linked-from"
        />
      </Container>
    </>
  );
}
