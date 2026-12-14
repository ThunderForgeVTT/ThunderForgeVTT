import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { ItemsSection } from "@/pages/world/compendium/CompendiumSections";
import { CompendiumDestination } from "./CompendiumDestination";

/** Spec 105 US6: `/world/:id/items`. */
export default function ItemsPage() {
  const { world, isGm } = useWorldFrame();
  return (
    <CompendiumDestination area="items" path="items">
      <ItemsSection worldId={world.id} isGm={isGm} />
    </CompendiumDestination>
  );
}
