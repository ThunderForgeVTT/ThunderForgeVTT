import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { NpcsSection } from "@/pages/world/compendium/CompendiumSections";
import { CompendiumDestination } from "./CompendiumDestination";

/** Spec 105 US6: `/world/:id/npcs`. */
export default function NpcsPage() {
  const { world, isGm } = useWorldFrame();
  return (
    <CompendiumDestination area="npcs" path="npcs">
      <NpcsSection
        worldId={world.id}
        isGm={isGm}
        gameSystemId={world.gameSystemId}
      />
    </CompendiumDestination>
  );
}
