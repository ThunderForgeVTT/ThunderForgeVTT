import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { BooksSection } from "@/pages/world/compendium/CompendiumSections";
import { CompendiumDestination } from "./CompendiumDestination";

/** Spec 105 US6: `/world/:id/books`. */
export default function BooksPage() {
  const { world, managesContent, ownsWorld } = useWorldFrame();
  return (
    <CompendiumDestination area="books" path="books">
      <BooksSection
        worldId={world.id}
        managesBooks={managesContent}
        isOwner={ownsWorld}
      />
    </CompendiumDestination>
  );
}
