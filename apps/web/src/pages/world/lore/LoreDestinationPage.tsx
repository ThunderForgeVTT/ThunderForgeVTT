import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import { createLoreEntry, getWorldLoreEntries } from "@/api/lore";
import { COMPENDIUM_OVERVIEW_SLUG } from "@/api/compendiumOverview";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { getWorldLorePins } from "@/api/lore";
import type { LorePinRecord } from "@/types/lore";
import { WorldMapViewer } from "@/pages/world/lore/WorldMapViewer";
import type { LoreEntryRecord } from "@/types/lore";
import { LoreBrowser } from "./LoreBrowser";
import { LoreAtoZ, LoreUpkeepPanel } from "./LoreIndexes";
import { LoreKindIndex, LoreKindsEditor } from "./LoreKinds";
import { LoreSearch } from "./LoreSearch";
import { useAssistantWrites } from "@/pages/world/useAssistantWrites";
import { useLoreChanged } from "./useLoreChanged";
import { LoreAutoLinkSwitch } from "./LoreAutoLinks";
import { LoreLinkProposals } from "./LoreLinkProposals";
import { LoreRelationshipTypes } from "./LoreRelationshipTypes";

/**
 * Spec 105 US2: `/world/:id/lore`, the lore's own page inside the world's
 * frame. A search over titles and text, the tree the Game Master filed the
 * lore in with its tags, what changed lately, and for the Game Master, a new
 * entry that may start hidden as a draft.
 *
 * Every read is the server's answer for this reader: a player sees only the
 * lore they may see, here as on every other page.
 */
const LORE_KINDS = ["lore_entry"] as const;

export default function LoreDestinationPage() {
  const { world, isGm } = useWorldFrame();
  const worldId = world.id;
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const query = params.get("q") ?? "";

  const [entries, setEntries] = useState<LoreEntryRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useResetOnChange(worldId, () => {
    setEntries(null);
    setError(null);
  });

  // Spec 108 (FR-032): entries pinned to the world's map.
  const [pins, setPins] = useState<LorePinRecord[]>([]);
  useEffect(() => {
    let live = true;
    if (!world.images?.map) return;
    getWorldLorePins(worldId)
      .then((found) => live && setPins(found))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [worldId, world.images?.map]);

  // Spec 107: an assistant's new lore arrives without a reload.
  const written = useAssistantWrites(worldId, LORE_KINDS);
  // Spec 113 (research R1): and anyone's lore change, too.
  const [changed, setChanged] = useState(0);
  useLoreChanged(worldId, "any", () => setChanged((n) => n + 1));
  useEffect(() => {
    let active = true;
    getWorldLoreEntries(worldId)
      .then((result) => {
        if (active) setEntries(result);
      })
      .catch((err: unknown) => {
        if (active) setError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      active = false;
    };
  }, [worldId, written, changed]);

  // Spec 021: the compendium overview is written from System settings, not
  // here.
  const lore = useMemo(
    () =>
      (entries ?? []).filter(
        (entry) => entry.slug !== COMPENDIUM_OVERVIEW_SLUG,
      ),
    [entries],
  );

  const setQuery = (value: string) => {
    const next = new URLSearchParams(params);
    if (value) next.set("q", value);
    else next.delete("q");
    setParams(next, { replace: true, preventScrollReset: true });
  };

  const [newTitle, setNewTitle] = useState("");
  const [newHidden, setNewHidden] = useState(false);
  const [creating, setCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const create = async () => {
    const title = newTitle.trim();
    if (!title || creating) return;
    setCreating(true);
    setCreateError(null);
    try {
      const entry = await createLoreEntry({
        worldId,
        title,
        hidden: newHidden,
      });
      void navigate(`/world/${worldId}/lore/${entry.id}/edit`);
    } catch (err) {
      setCreateError(err instanceof Error ? err.message : String(err));
      setCreating(false);
    }
  };

  return (
    <div className="grid min-w-0 gap-8" data-testid="lore-destination">
      <SEO
        title={`${world.name} — Lore`}
        description="What is written about this world."
        canonicalPath={`/world/${worldId}/lore`}
        noindex
      />
      <header className="grid gap-1">
        <h2 className="text-2xl font-semibold">Lore</h2>
        <p className="max-w-[70ch] text-sm text-muted-foreground">
          {isGm
            ? "Everything written about this world. Hidden entries are yours until you show them."
            : "What your table knows about this world."}
          {entries
            ? ` ${lore.length} ${lore.length === 1 ? "entry" : "entries"}.`
            : null}
        </p>
      </header>

      {/* Spec 105 (FR-032): the world's map leads the page, when it has one. */}
      {world.images?.map ? (
        <WorldMapViewer
          map={world.images.map}
          worldName={world.name}
          worldId={worldId}
          pins={pins}
        />
      ) : null}

      <LoreSearch worldId={worldId} query={query} onQueryChange={setQuery} />

      {error ? (
        <p className="text-sm text-destructive" role="alert">
          The lore could not be loaded: {error}
        </p>
      ) : entries === null ? (
        <Loader label="Loading lore" />
      ) : query.trim() ? null : (
        <>
          <LoreBrowser worldId={worldId} entries={lore} />
          <LoreAtoZ worldId={worldId} entries={lore} />
          <LoreKindIndex worldId={worldId} />
          <Link
            to={`/world/${worldId}/lore/timeline`}
            className="justify-self-start text-sm font-medium text-primary hover:underline"
            data-testid="lore-timeline-link"
          >
            Timeline →
          </Link>
          <Link
            to={`/world/${worldId}/lore/graph`}
            className="justify-self-start text-sm font-medium text-primary hover:underline"
            data-testid="lore-graph-link"
          >
            Relationships graph →
          </Link>
          <Link
            to={`/world/${worldId}/lore/recaps`}
            className="justify-self-start text-sm font-medium text-primary hover:underline"
            data-testid="lore-recaps-link"
          >
            Session recaps →
          </Link>
        </>
      )}

      {isGm && entries ? <LoreUpkeepPanel worldId={worldId} /> : null}
      {isGm ? <LoreAutoLinkSwitch worldId={worldId} /> : null}
      {isGm ? <LoreLinkProposals worldId={worldId} /> : null}
      {isGm ? <LoreKindsEditor worldId={worldId} /> : null}
      {isGm ? <LoreRelationshipTypes worldId={worldId} /> : null}

      {isGm ? (
        <form
          className="grid gap-3 rounded-xl border border-border p-4"
          onSubmit={(event) => {
            event.preventDefault();
            void create();
          }}
          data-testid="lore-new-entry"
        >
          <h3 className="font-semibold">New entry</h3>
          <div className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
            <Input
              value={newTitle}
              onChange={(event) => setNewTitle(event.target.value)}
              placeholder="Title"
              aria-label="New lore entry title"
              disabled={creating}
              data-testid="new-lore-entry-title-input"
            />
            <Button
              type="submit"
              icon="quill"
              disabled={creating || !newTitle.trim()}
              data-testid="add-lore-entry-button"
            >
              {creating ? "Creating…" : "Create"}
            </Button>
          </div>
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={newHidden}
              onCheckedChange={(checked) => setNewHidden(checked === true)}
              data-testid="new-lore-entry-hidden"
            />
            Hidden from players (a draft)
          </label>
          {createError ? (
            <p className="text-sm text-destructive" role="alert">
              {createError}
            </p>
          ) : null}
        </form>
      ) : null}
    </div>
  );
}
