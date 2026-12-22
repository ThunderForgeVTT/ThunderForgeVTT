import { useEffect, useMemo, useState } from "react";
import { getLoreEntry } from "@/api/lore";
import { COMPENDIUM_OVERVIEW_SLUG } from "@/api/compendiumOverview";
import type { WorldItemWithPrice } from "@/api/items";
import {
  DEFAULT_VOCABULARY,
  getAbilityVocabulary,
  type AbilityVocabulary,
} from "@/abilities/vocabulary";
import { BroughtByPlayers } from "@/components/world/staged/BroughtByPlayers";
import { AbilityCompendiumTab } from "@/pages/world/compendium/AbilityCompendiumTab";
import { AbilityPreviewPanel } from "@/pages/world/compendium/AbilityPreviewPanel";
import { ActorPreviewPanel } from "@/pages/world/compendium/ActorPreviewPanel";
import { BookListTab } from "@/pages/world/compendium/BookListTab";
import { ItemCompendiumTab } from "@/pages/world/compendium/ItemCompendiumTab";
import { ItemPreviewPanel } from "@/pages/world/compendium/ItemPreviewPanel";
import { LorePreview } from "@/pages/world/lore/LorePreview";
import { NpcCompendiumTab } from "@/pages/world/compendium/NpcCompendiumTab";
import { LoreMarkdownRenderer } from "@/pages/world/lore/LoreMarkdownRenderer";
import type { WorldAbilityRecord } from "@/types/ability";
import type { WorldActorRecord } from "@/types/actor";
import { useAssistantWrites } from "@/pages/world/useAssistantWrites";

/**
 * The world compendium's parts as sections of the world's page
 * (`WorldSectionsPage`). Spec 011's portal was one route with a tab per
 * kind; each tab is now its own section with its own address
 * (`/world/:id/compendium?tab=<kind>`, the address the tab had), so the nav,
 * a link and the scroll all land on the same place.
 *
 * Each section keeps its own selection. A preview open in NPCs no longer
 * closes because Items was looked at.
 */

interface SectionProps {
  worldId: string;
  isGm: boolean;
}

/** A list beside the preview of what is selected in it, from `lg` up. */
const ACTOR_KINDS = ["actor"] as const;
const ITEM_KINDS = ["item"] as const;
const ABILITY_KINDS = ["ability"] as const;

const LIST_AND_PREVIEW = "grid gap-4 lg:grid-cols-[2fr_1fr]";

/**
 * Spec 021: the compendium's introduction is Game Master-authored Markdown
 * (a reserved lore entry, edited from System settings). Shown above NPCs, at
 * the top of the compendium; nothing at all until a Game Master writes it.
 */
function CompendiumIntroduction({ worldId }: { worldId: string }) {
  const [html, setHtml] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    getLoreEntry(worldId, COMPENDIUM_OVERVIEW_SLUG)
      .then((entry) => {
        if (active)
          setHtml(entry && !entry.moderated ? entry.renderedHtml : null);
      })
      .catch(() => {
        if (active) setHtml(null);
      });
    return () => {
      active = false;
    };
  }, [worldId]);
  return html ? (
    <LoreMarkdownRenderer
      html={html}
      className="max-w-[75ch] text-sm text-muted-foreground"
    />
  ) : null;
}

export function NpcsSection({
  worldId,
  isGm,
  gameSystemId,
}: SectionProps & { gameSystemId: string | null | undefined }) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [roster, setRoster] = useState<WorldActorRecord[]>([]);
  // Spec 107: an assistant's new character arrives without a reload.
  const written = useAssistantWrites(worldId, ACTOR_KINDS);
  const selected = useMemo(
    () => roster.find((actor) => actor.id === selectedId) ?? null,
    [roster, selectedId],
  );
  return (
    <div className="grid gap-4" data-testid="world-compendium-page">
      <CompendiumIntroduction worldId={worldId} />
      <div className={LIST_AND_PREVIEW}>
        <NpcCompendiumTab
          worldId={worldId}
          gameSystemId={gameSystemId ?? undefined}
          onSelect={setSelectedId}
          selectedActorId={selectedId}
          isGm={isGm}
          onRosterLoaded={setRoster}
          refreshKey={written}
        />
        <ActorPreviewPanel
          worldId={worldId}
          actor={selected}
          onClose={() => setSelectedId(null)}
        />
      </div>
    </div>
  );
}

/** Spec 105 (FR-010): a preview; the lore has its own page now. */
export function LoreSection({ worldId }: SectionProps) {
  return <LorePreview worldId={worldId} />;
}

export function ItemsSection({ worldId, isGm }: SectionProps) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [catalog, setCatalog] = useState<WorldItemWithPrice[]>([]);
  const written = useAssistantWrites(worldId, ITEM_KINDS);
  const selected = useMemo(
    () => catalog.find((item) => item.id === selectedId) ?? null,
    [catalog, selectedId],
  );
  return (
    <div className={LIST_AND_PREVIEW}>
      <ItemCompendiumTab
        worldId={worldId}
        onSelect={setSelectedId}
        selectedItemId={selectedId}
        isGm={isGm}
        onCatalogLoaded={setCatalog}
        refreshKey={written}
      />
      <ItemPreviewPanel
        worldId={worldId}
        item={selected}
        onClose={() => setSelectedId(null)}
      />
    </div>
  );
}

/** Spec 050 US3 and spec 049 FR-042: which books this table is running. */
export function BooksSection({
  worldId,
  managesBooks,
  isOwner,
}: {
  worldId: string;
  managesBooks: boolean;
  isOwner: boolean;
}) {
  return (
    <BookListTab
      worldId={worldId}
      managesBooks={managesBooks}
      isOwner={isOwner}
    />
  );
}

export function AbilitiesSection({
  worldId,
  isGm,
  vocabulary,
  gameSystemId,
}: SectionProps & {
  vocabulary: AbilityVocabulary;
  gameSystemId?: string | null;
}) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [catalog, setCatalog] = useState<WorldAbilityRecord[]>([]);
  const written = useAssistantWrites(worldId, ABILITY_KINDS);
  const selected = useMemo(
    () => catalog.find((ability) => ability.id === selectedId) ?? null,
    [catalog, selectedId],
  );
  return (
    <div className={LIST_AND_PREVIEW}>
      <AbilityCompendiumTab
        worldId={worldId}
        onSelect={setSelectedId}
        selectedAbilityId={selectedId}
        isGm={isGm}
        vocabulary={vocabulary}
        onCatalogLoaded={setCatalog}
        refreshKey={written}
        gameSystemId={gameSystemId}
      />
      <AbilityPreviewPanel
        worldId={worldId}
        ability={selected}
        vocabulary={vocabulary}
        onClose={() => setSelectedId(null)}
      />
    </div>
  );
}

/** Spec 048 US3 (FR-034): what players brought, waiting to be adopted. */
export function BroughtSection({ worldId }: { worldId: string }) {
  return <BroughtByPlayers worldId={worldId} />;
}

/**
 * Spec 033: what this world calls its abilities, assembled by the server so
 * every surface naming a type agrees (FR-006). `DEFAULT_VOCABULARY` until it
 * arrives, and if it never does: every lookup is total, so no label is ever
 * blank (SC-013).
 */
export function useAbilityVocabulary(
  worldId: string,
  gameSystemId: string | null | undefined,
): AbilityVocabulary {
  const [vocabulary, setVocabulary] =
    useState<AbilityVocabulary>(DEFAULT_VOCABULARY);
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
  return vocabulary;
}
