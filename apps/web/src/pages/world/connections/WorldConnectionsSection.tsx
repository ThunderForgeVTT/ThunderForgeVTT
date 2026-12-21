import { useId, type ReactNode } from "react";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useWorldRole } from "@/hooks/useWorldRole";
import { useKnownWorld } from "@/hooks/world-chrome-context";
import { AuthoringToolGrantsCard } from "@/pages/world/connections/AuthoringToolGrantsCard";
import { LoreRepositoryCard } from "@/pages/world/connections/LoreRepositoryCard";
import { GameMastersSideOfTheTable } from "@/pages/world/settings/GameMastersSideOfTheTable";

/**
 * The anchors of the Connections page's sections (spec 123
 * contracts/companion.md §4). The old addresses on the system settings page
 * (`settings/system#lore-repository`, `#authoring-tools`) lead here.
 */
export const CONNECTIONS_ANCHORS = {
  discord: "discord",
  loreRepository: "lore-repository",
  authoringTools: "authoring-tools",
} as const;

/**
 * One of the page's sections, with the anchor an address can name. The
 * world's stream scrolls on to the anchor once the section has loaded.
 */
function ConnectionSection({
  anchor,
  title,
  description,
  children,
}: {
  anchor: string;
  title: string;
  description: string;
  children: ReactNode;
}) {
  const headingId = useId();
  return (
    <section
      id={anchor}
      className="grid scroll-mt-24 gap-4"
      aria-labelledby={headingId}
      data-testid={`world-connections-${anchor}`}
    >
      <div className="grid gap-1">
        <h3 id={headingId} className="text-lg font-semibold">
          {title}
        </h3>
        <p className="max-w-prose text-sm text-muted-foreground">
          {description}
        </p>
      </div>
      {children}
    </section>
  );
}

/**
 * Spec 123 US3 (FR-035): where the world's Discord server is registered.
 * Built by T032; until then the slot renders nothing, so the page shows the
 * world's other connections only, as it must with the feature off.
 */
function DiscordSectionSlot(_props: { worldId: string }) {
  return null;
}

/**
 * Spec 123 US3 (FR-035, research D8): the world's links to the outside, in
 * one place, for its Game Masters. Each section keeps its own rule: the lore
 * repository stays Owner-only, as every mutation behind it requires (spec
 * 034 FR-002); authoring tool grants are open to any Game Master (spec 031
 * FR-046). The world's assistant policy stays in its settings: assistants
 * are connected to a person's account, not to a world.
 */
export function WorldConnectionsSection({ worldId }: { worldId: string }) {
  const { world, known } = useKnownWorld(worldId);
  const { isGm, role, loading: roleLoading } = useWorldRole(worldId, world);

  if (!known || roleLoading) {
    return <Loader label="Loading connections" />;
  }
  if (!world) return null;
  // The area is offered to Game Masters only; a Player who types the
  // address in is told, as on the settings page.
  if (!isGm) {
    return <GameMastersSideOfTheTable worldId={worldId} />;
  }

  return (
    <div
      className="grid w-full max-w-5xl gap-10"
      data-testid="world-connections-page"
    >
      <DiscordSectionSlot worldId={worldId} />

      {role === "Owner" ? (
        <ConnectionSection
          anchor={CONNECTIONS_ANCHORS.loreRepository}
          title="Lore repository"
          description="A git repository this world's lore is mirrored to, and read back from."
        >
          <LoreRepositoryCard worldId={worldId} />
        </ConnectionSection>
      ) : null}

      <ConnectionSection
        anchor={CONNECTIONS_ANCHORS.authoringTools}
        title="Authoring tools"
        description="Which of the map's tools each player may use."
      >
        <AuthoringToolGrantsCard worldId={worldId} />
      </ConnectionSection>
    </div>
  );
}
