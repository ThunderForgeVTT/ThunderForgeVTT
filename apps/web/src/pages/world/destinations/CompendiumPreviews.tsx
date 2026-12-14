import { getWorldAbilities } from "@/api/abilities";
import { getWorldActors } from "@/api/actors";
import { getWorldItems } from "@/api/items";
import { worldBookList } from "@/pages/world/compendium/worldBooks";
import { CompendiumPreview, type PreviewEntry } from "./CompendiumPreview";

/**
 * Spec 105 (T070): the home's NPCs, items, abilities and books sections, each
 * a preview of its own page. The loaders live at module level so a preview
 * does not refetch on every render of the home.
 */

const byTitle = (a: PreviewEntry, b: PreviewEntry) =>
  a.title.localeCompare(b.title);

const loadNpcs = async (worldId: string): Promise<PreviewEntry[]> =>
  (await getWorldActors(worldId))
    .filter((actor) => actor.isNpc)
    .map((actor) => ({
      id: actor.id,
      title: actor.label,
      href: `/world/${worldId}/actor/${actor.id}/view`,
    }))
    .sort(byTitle);

const loadItems = async (worldId: string): Promise<PreviewEntry[]> =>
  (await getWorldItems(worldId))
    .map((item) => ({
      id: item.id,
      title: item.name,
      href: `/world/${worldId}/item/${item.id}/view`,
    }))
    .sort(byTitle);

const loadAbilities = async (worldId: string): Promise<PreviewEntry[]> =>
  (await getWorldAbilities(worldId))
    .map((ability) => ({
      id: ability.id,
      title: ability.name,
      href: `/world/${worldId}/ability/${ability.id}/view`,
    }))
    .sort(byTitle);

// A book has no page of its own; each leads to the books' page.
const loadBooks = async (worldId: string): Promise<PreviewEntry[]> =>
  (await worldBookList(worldId))
    .map((book) => ({
      id: book.compendiumId,
      title: book.bookTitle,
      href: `/world/${worldId}/books`,
    }))
    .sort(byTitle);

export function NpcsPreview({
  worldId,
  noun = "NPCs",
}: {
  worldId: string;
  noun?: string;
}) {
  return (
    <CompendiumPreview
      worldId={worldId}
      kind="npcs"
      noun={noun}
      icon="skull"
      destination={`/world/${worldId}/npcs`}
      load={loadNpcs}
    />
  );
}

export function ItemsPreview({ worldId }: { worldId: string }) {
  return (
    <CompendiumPreview
      worldId={worldId}
      kind="items"
      noun="items"
      icon="inventory"
      destination={`/world/${worldId}/items`}
      load={loadItems}
    />
  );
}

export function AbilitiesPreview({
  worldId,
  noun,
}: {
  worldId: string;
  noun: string;
}) {
  return (
    <CompendiumPreview
      worldId={worldId}
      kind="abilities"
      noun={noun}
      icon="spells"
      destination={`/world/${worldId}/abilities`}
      load={loadAbilities}
    />
  );
}

export function BooksPreview({ worldId }: { worldId: string }) {
  return (
    <CompendiumPreview
      worldId={worldId}
      kind="books"
      noun="books"
      icon="quill"
      destination={`/world/${worldId}/books`}
      load={loadBooks}
    />
  );
}
