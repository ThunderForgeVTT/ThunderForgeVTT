import { getWorldAbilities } from "@/api/abilities";
import { getWorldActors } from "@/api/actors";
import { getWorldItems } from "@/api/items";
import { worldBookList } from "@/pages/world/compendium/worldBooks";
import { CompendiumPreview, type PreviewEntry } from "./CompendiumPreview";

/**
 * Spec 105 (T070): the home's actors, items, abilities and books sections, each
 * a preview of its own page. The loaders live at module level so a preview
 * does not refetch on every render of the home.
 */

const byTitle = (a: PreviewEntry, b: PreviewEntry) =>
  a.title.localeCompare(b.title);

// Player characters first, the way the Actors page has them.
const loadActors = async (worldId: string): Promise<PreviewEntry[]> => {
  // A hazard or a prop is an actor to the board, not someone to list here.
  const actors = (await getWorldActors(worldId)).filter(
    ({ actorType }) =>
      !actorType || actorType === "character" || actorType === "npc",
  );
  const entries = (isNpc: boolean) =>
    actors
      .filter((actor) => actor.isNpc === isNpc)
      .map((actor) => ({
        id: actor.id,
        title: actor.label,
        href: `/world/${worldId}/actor/${actor.id}/view`,
      }))
      .sort(byTitle);
  return [...entries(false), ...entries(true)];
};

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

export function ActorsPreview({ worldId }: { worldId: string }) {
  return (
    <CompendiumPreview
      worldId={worldId}
      kind="actors"
      noun="actors"
      icon="skull"
      destination={`/world/${worldId}/actors`}
      load={loadActors}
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
