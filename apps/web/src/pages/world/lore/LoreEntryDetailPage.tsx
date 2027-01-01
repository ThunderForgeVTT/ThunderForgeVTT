import { useEffect, useState } from "react";
import { LoreHiddenAndShown } from "@/pages/world/reveals/LoreHiddenAndShown";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { Link, Navigate, useNavigate, useParams } from "react-router-dom";
import {
  createLoreEntry,
  deleteLoreEntry,
  getLoreEntry,
  moveLoreEntry,
  updateLoreEntry,
} from "@/api/lore";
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
import { LazyLoreMarkdownEditor } from "@/pages/world/lore/LazyLoreMarkdownEditor";
import { LoreMarkdownRenderer } from "@/pages/world/lore/LoreMarkdownRenderer";
import { LoreCover } from "@/pages/world/lore/LoreCover";
import { LoreImageryEditor } from "@/pages/world/lore/LoreImageryEditor";
import { PLACE_KIND } from "@/api/pictureReferences";
import { PlaceViewsEditor } from "@/pages/world/lore/PlaceViewsEditor";
import { LoreOrganisationPanel } from "@/pages/world/lore/LoreOrganisationPanel";
import { LoreOwnershipBlock } from "@/pages/world/lore/LoreOwnershipBlock";
import { LoreInfobox, LoreInfoboxEditor } from "@/pages/world/lore/LoreInfobox";
import {
  LoreDateEditor,
  LoreLastCameUp,
  LorePinPlacer,
  LoreWhen,
} from "@/pages/world/lore/LoreTimeAndPlace";
import {
  LoreNote,
  LoreSecretsPanel,
} from "@/pages/world/lore/LoreSecretsPanel";
import {
  LoreAliasesEditor,
  LoreContents,
  LoreUnlinkedMentions,
} from "@/pages/world/lore/LoreWikiPanels";
import type { LoreEntryRecord } from "@/types/lore";
import type { WorldRecord } from "@/types/world";
import { LinkedFromPanel } from "@/pages/world/links/LinkedFromPanel";
import { AiAssistedTag } from "@thunderforge/ui/ai-assisted-tag.tsx";
import { ImageProvenanceMark } from "@/components/images/ImageProvenanceMark";
import { useImageProvenance } from "@/hooks/useImageProvenance";
import { useLoreChanged } from "@/pages/world/lore/useLoreChanged";
import { getLoreAutoLinks } from "@/api/loreLinking";
import { LoreMembersPanel } from "@/pages/world/lore/LoreMembersPanel";
import { LoreRelationshipsPanel } from "@/pages/world/lore/LoreRelationshipsPanel";
import {
  LoreAutoLinks,
  linkedNamesNote,
} from "@/pages/world/lore/LoreAutoLinks";

export interface LoreEntryDetailPageProps {
  mode: "view" | "edit";
}

/**
 * Spec 012 (T029, T036, T044, T045, T050): `/world/:id/lore/:slug/view`
 * and `.../edit` — dedicated, linkable, shareable lore entry routes.
 * Mirrors `ActorDetailPage.tsx`'s structure closely. View mode is
 * available to anyone with at least Viewer access (default); edit mode
 * requires Editor-or-Owner `myPermissionLevel` (server-enforced
 * regardless of this client-side redirect, Principle III). DM viewers
 * additionally see the ownership block (T029c) while editing.
 */
export default function LoreEntryDetailPage({
  mode,
}: LoreEntryDetailPageProps) {
  const { id: worldId = "", slug = "" } = useParams();
  const navigate = useNavigate();
  const [world, setWorld] = useState<WorldRecord | null>(null);
  const [entry, setEntry] = useState<LoreEntryRecord | null | undefined>(
    undefined,
  );
  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [isDeleting, setIsDeleting] = useState(false);
  const [copyStatus, setCopyStatus] = useState<string | null>(null);
  const { isGm: isDm } = useWorldRole(worldId, world);
  // Spec 112 US5: a generated cover or lead says so.
  const { marks } = useImageProvenance(
    entry ? { kind: "lore", loreEntryId: entry.id } : null,
    `${entry?.cover?.assetId}:${entry?.lead?.assetId}`,
  );

  // Spec 113 (research R1): while reading, any lore change reloads the
  // entry and its backlinks, so another member's save shows without a
  // reload. While editing, nothing is reloaded under the author's hands.
  const [reloadKey, setReloadKey] = useState(0);
  useLoreChanged(worldId, "any", () => {
    if (mode === "view") setReloadKey((k) => k + 1);
  });

  // Reset during render rather than at the top of the effect below: this
  // is state derived from the arguments, and doing it in the effect commits
  // one render pairing the new key with the previous key's data.
  useResetOnChange(`${worldId}|${slug}`, () => {
    setEntry(undefined);
  });

  useEffect(() => {
    let active = true;

    Promise.all([getWorld(worldId), getLoreEntry(worldId, slug)])
      .then(([worldResult, entryResult]) => {
        if (!active) {
          return;
        }
        setWorld(worldResult);
        setEntry(entryResult);
        if (entryResult) {
          setTitle(entryResult.title);
          setContent(entryResult.content);
        }
      })
      .catch(() => {
        if (active) {
          setEntry(null);
        }
      });

    return () => {
      active = false;
    };
  }, [worldId, slug, reloadKey]);

  if (entry === undefined) {
    return <Loader fullScreen label="Loading lore entry" />;
  }

  // T045: graceful not-found state — a stale slug (FR-014) or denied
  // access (FR-015) both surface as `null` from the query, never an error.
  if (!entry) {
    return (
      <Container>
        <main className="grid min-h-[60vh] place-items-center py-16">
          <Card className="grid gap-3 p-6 text-center">
            <h1 className="text-xl font-semibold">Lore entry not found</h1>
            <p className="text-muted-foreground">
              This entry doesn't exist, its link may be out of date, or you
              don't have access to it.
            </p>
            <Link
              to={`/world/${worldId}/compendium`}
              className="text-primary hover:underline"
            >
              Back to compendium
            </Link>
          </Card>
        </main>
      </Container>
    );
  }

  // Spec 105 (FR-011): an entry's address is its id. A link written with the
  // old title slug still opens it, and moves to the address that lasts.
  if (entry.id !== slug) {
    return (
      <Navigate to={`/world/${worldId}/lore/${entry.id}/${mode}`} replace />
    );
  }

  // A Viewer-only caller reaching /edit is redirected to /view — the
  // server independently rejects the mutation regardless (Principle III).
  if (mode === "edit" && entry.myPermissionLevel === "VIEWER") {
    return <Navigate to={`/world/${worldId}/lore/${entry.id}/view`} replace />;
  }

  if (entry.moderated) {
    return (
      <Container className="grid max-w-2xl gap-6 py-10">
        <Link
          to={`/world/${worldId}/compendium`}
          className="justify-self-start text-primary hover:underline"
        >
          Back to compendium
        </Link>
        <ModeratedContentBanner
          caseId={entry.moderationCaseId}
          isOwner={entry.myPermissionLevel === "OWNER"}
        />
      </Container>
    );
  }

  const canEdit = entry.myPermissionLevel !== "VIEWER";
  const canDelete = entry.myPermissionLevel === "OWNER";

  const handleSave = async () => {
    setIsSaving(true);
    setStatus(null);
    try {
      const updated = await updateLoreEntry({
        loreEntryId: entry.id,
        title: title !== entry.title ? title : undefined,
        content: content !== entry.content ? content : undefined,
        expectedCurrentRevisionId: entry.currentRevisionId,
      });
      setEntry(updated);
      setTitle(updated.title);
      setContent(updated.content);
      // Spec 113 (FR-006): how many names this save linked.
      const note = await getLoreAutoLinks(updated.id)
        .then(linkedNamesNote)
        .catch(() => null);
      setStatus(note ? `Saved. ${note}` : "Saved.");
      // Spec 105 (FR-011): addresses are the entry's id, which a rename
      // does not change; an entry still opened by an old slug moves to it.
      if (updated.id !== slug) {
        navigate(`/world/${worldId}/lore/${updated.id}/edit`, {
          replace: true,
        });
      }
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to save lore entry",
      );
    } finally {
      setIsSaving(false);
    }
  };

  const handleDelete = async () => {
    setIsDeleting(true);
    setStatus(null);
    try {
      await deleteLoreEntry(entry.id);
      navigate(`/world/${worldId}/compendium`);
    } catch (err) {
      setStatus(
        err instanceof Error ? err.message : "Failed to delete lore entry",
      );
      setIsDeleting(false);
    }
  };

  const handleCopyLink = async () => {
    const url = `${window.location.origin}/world/${worldId}/lore/${entry.id}/view`;
    try {
      await navigator.clipboard.writeText(url);
      setCopyStatus("Link copied.");
    } catch {
      setCopyStatus(url);
    }
    setTimeout(() => setCopyStatus(null), 3000);
  };

  // Spec 108 (FR-013): a red link writes the entry it asks for, filed
  // under the entry that asked and hidden until the Game Master shows it.
  const writeMissing = async (title: string) => {
    const made = await createLoreEntry({ worldId, title, hidden: true });
    await moveLoreEntry(made.id, entry.id).catch(() => undefined);
    navigate(`/world/${worldId}/lore/${made.id}/edit`);
  };

  return (
    <>
      <SEO
        title={`${entry.title} — ${mode === "edit" ? "Edit" : "View"}`}
        description="Lore entry"
        noindex
      />
      <Container className="grid max-w-3xl gap-6 py-10">
        <Button
          variant="ghost"
          size="sm"
          icon="arrow-left"
          className="justify-self-start"
          onClick={() => navigate(`/world/${worldId}/compendium`)}
        >
          Back to compendium
        </Button>

        {/* Spec 108 (US1): the cover, with the title set over its foot. */}
        {entry.cover ? (
          <LoreCover cover={entry.cover}>
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              Lore entry
            </p>
            <h1 className="text-2xl font-semibold text-balance sm:text-4xl">
              {entry.title}
            </h1>
          </LoreCover>
        ) : null}

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            {entry.cover ? null : (
              <>
                <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
                  Lore entry
                </p>
                <h1 className="text-2xl font-semibold">{entry.title}</h1>
              </>
            )}
            <LoreWhen worldId={worldId} entry={entry} />
            <LoreLastCameUp worldId={worldId} entry={entry} />
            {entry.aiAssisted ? (
              <AiAssistedTag tag={entry.aiAssisted} className="mt-1" />
            ) : null}
            <div className="mt-1 flex flex-wrap gap-2">
              <ImageProvenanceMark
                mark={entry.cover ? marks[entry.cover.assetId] : undefined}
                testId="lore-view-cover-generated"
              />
              <ImageProvenanceMark
                mark={entry.lead ? marks[entry.lead.assetId] : undefined}
                testId="lore-view-lead-generated"
              />
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            {canEdit && mode === "view" ? (
              <Button
                variant="secondary"
                onClick={() =>
                  navigate(`/world/${worldId}/lore/${entry.id}/edit`)
                }
              >
                Edit
              </Button>
            ) : null}
            <Button
              variant="ghost"
              icon="link"
              onClick={() => void handleCopyLink()}
            >
              Copy link
            </Button>
            <Button
              asChild
              variant="ghost"
              icon="rune"
              data-testid="lore-view-history-link"
            >
              <Link to={`/world/${worldId}/lore/${entry.id}/history`}>
                History
              </Link>
            </Button>
            {canDelete && mode === "edit" ? (
              <Button
                variant="danger"
                icon="trash"
                onClick={() => void handleDelete()}
                disabled={isDeleting}
              >
                {isDeleting ? "Deleting..." : "Delete"}
              </Button>
            ) : null}
          </div>
        </div>

        {copyStatus ? (
          <StatusBadge variant="info">{copyStatus}</StatusBadge>
        ) : null}

        {/* The contents and infobox take a column in the page's right margin
            only from 90rem; narrower, there is no margin to take, and they sit
            above the text as on a phone. */}
        <div
          className={
            mode === "edit"
              ? "grid min-w-0"
              : "grid min-w-0 gap-6 min-[90rem]:-mr-60 min-[90rem]:grid-cols-[minmax(0,1fr)_13rem]"
          }
        >
          {mode === "edit" ? null : (
            <div className="grid content-start gap-4 min-[90rem]:order-last">
              {entry.infobox ? <LoreInfobox infobox={entry.infobox} /> : null}
              <LoreContents html={entry.renderedHtml} />
            </div>
          )}
          <Card className="grid min-w-0 gap-4 p-6">
            {mode === "edit" ? (
              <>
                <Field label="Title" htmlFor="lore-entry-title">
                  <Input
                    id="lore-entry-title"
                    value={title}
                    onChange={(e) => setTitle(e.target.value)}
                  />
                </Field>
                <Field label="Content" htmlFor="lore-entry-content">
                  <LazyLoreMarkdownEditor
                    loreEntryId={entry.id}
                    worldId={worldId}
                    value={content}
                    onChange={setContent}
                    disabled={isSaving}
                  />
                </Field>
                <div className="flex gap-3">
                  <Button onClick={() => void handleSave()} disabled={isSaving}>
                    {isSaving ? "Saving..." : "Save"}
                  </Button>
                  <Button
                    variant="ghost"
                    onClick={() =>
                      navigate(`/world/${worldId}/lore/${entry.id}/view`)
                    }
                  >
                    Cancel
                  </Button>
                </div>
                {status ? (
                  <StatusBadge
                    variant={status.startsWith("Saved.") ? "success" : "danger"}
                  >
                    {status}
                  </StatusBadge>
                ) : null}
              </>
            ) : (
              <LoreMarkdownRenderer
                html={entry.renderedHtml}
                lead={entry.lead}
                dropCap={entry.dropCap}
                worldId={worldId}
                onWriteMissing={canEdit ? writeMissing : undefined}
              />
            )}
          </Card>
        </div>

        {canEdit && mode === "edit" ? (
          <LoreInfoboxEditor
            worldId={worldId}
            entry={entry}
            onEntryChanged={(updated) => setEntry({ ...entry, ...updated })}
          />
        ) : null}

        {canEdit && mode === "edit" ? (
          <>
            <LoreDateEditor
              worldId={worldId}
              entry={entry}
              onEntryChanged={(change) => setEntry({ ...entry, ...change })}
            />
            <LorePinPlacer
              map={world?.images?.map}
              entry={entry}
              onEntryChanged={(change) => setEntry({ ...entry, ...change })}
            />
          </>
        ) : null}

        {isDm && mode !== "edit" ? (
          <LoreSecretsPanel
            worldId={worldId}
            loreEntryId={entry.id}
            refreshKey={entry.currentRevisionId ?? ""}
          />
        ) : null}

        {!isDm && mode !== "edit" ? <LoreNote loreEntryId={entry.id} /> : null}

        {canEdit && mode === "edit" ? (
          <LoreAutoLinks
            loreEntryId={entry.id}
            revisionId={entry.currentRevisionId}
            onUndone={(saved) => {
              setEntry({ ...entry, ...saved });
              setContent(saved.content);
            }}
          />
        ) : null}

        {canEdit && mode === "edit" ? (
          <LoreAliasesEditor
            loreEntryId={entry.id}
            aliases={entry.aliases ?? []}
            onChange={(aliases) => setEntry({ ...entry, aliases })}
          />
        ) : null}

        {isDm && mode !== "edit" ? (
          <LoreUnlinkedMentions
            worldId={worldId}
            loreEntryId={entry.id}
            refreshKey={[
              entry.title,
              ...(entry.aliases ?? []).map((a) => a.alias),
            ].join("|")}
          />
        ) : null}

        {mode === "edit" ? (
          <LoreImageryEditor
            entry={entry}
            onEntryChanged={(updated) => setEntry({ ...entry, ...updated })}
          />
        ) : null}

        {canEdit && mode === "edit" && entry.kind === PLACE_KIND ? (
          <PlaceViewsEditor worldId={worldId} entryId={entry.id} />
        ) : null}

        {/* Spec 031 (T072, FR-038): where this entry files, what it is
            tagged, and the tree it belongs to. Above the backlinks because
            the tree is how a reader navigates on purpose, and backlinks are
            what they stumble into. */}
        <LoreOrganisationPanel
          worldId={worldId}
          entry={entry}
          canEdit={canEdit}
          onEntryChanged={setEntry}
        />

        {/* Spec 113 US3: how this entry is related to others. */}
        {mode !== "edit" ? (
          <LoreRelationshipsPanel
            worldId={worldId}
            loreEntryId={entry.id}
            canEdit={canEdit}
            isGm={isDm}
          />
        ) : null}

        {/* Spec 132 US7: who calls this place home, or is in this faction. */}
        {mode !== "edit" ? (
          <LoreMembersPanel
            key={entry.id}
            worldId={worldId}
            loreEntryId={entry.id}
            entryKind={entry.kind}
          />
        ) : null}

        {/* T036 (FR-006), spec 105 (FR-022): everything linking here, of any
            kind, as far as the reader may see. */}
        <LinkedFromPanel
          key={reloadKey}
          worldId={worldId}
          kind="LORE_ENTRY"
          id={entry.id}
          testId="lore-linked-from"
        />

        {/* Spec 105 (FR-019): hidden from players, and who has been shown. */}
        {isDm && mode !== "edit" ? (
          <LoreHiddenAndShown
            worldId={worldId}
            entry={entry}
            onHiddenChanged={(hidden) => setEntry({ ...entry, hidden })}
          />
        ) : null}

        {isDm && mode === "edit" ? (
          <LoreOwnershipBlock
            loreEntryId={entry.id}
            worldId={worldId}
            world={world}
          />
        ) : null}
      </Container>
    </>
  );
}
