import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { AbilitiesSection } from "@/pages/world/compendium/CompendiumSections";
import { CompendiumDestination } from "./CompendiumDestination";

/** Spec 105 US6: `/world/:id/abilities`, in the system's own word. */
export default function AbilitiesPage() {
  const { world, isGm, vocabulary } = useWorldFrame();
  return (
    <CompendiumDestination area="abilities" path="abilities">
      <AbilitiesSection
        worldId={world.id}
        isGm={isGm}
        vocabulary={vocabulary}
        gameSystemId={world.gameSystemId}
      />
    </CompendiumDestination>
  );
}
