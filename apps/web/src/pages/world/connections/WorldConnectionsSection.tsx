import { Suspense, lazy, useId, type ReactNode } from "react";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import {
  FEATURE_CONNECTION_SHARING,
  FEATURE_DISCORD_COMPANION,
  FEATURE_IMAGE_GENERATION,
} from "@/api/featureFlags";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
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
  sharedGenerators: "shared-generators",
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

/** Spec 123 US2/US3: loaded only while the feature is on. */
const WorldDiscordCard = lazy(retryImport(() => import("./WorldDiscordCard")));

/** Spec 125: loaded only while image generation and sharing are on. */
const SharedGeneratorsCard = lazy(
  retryImport(() => import("./SharedGeneratorsCard")),
);

function SharedGeneratorsSection({
  worldId,
  isGm = false,
}: {
  worldId: string;
  isGm?: boolean;
}) {
  return (
    <ConnectionSection
      anchor={CONNECTIONS_ANCHORS.sharedGenerators}
      title="Shared generators"
      description="Image generators members share with this world, and how each stands for you now."
    >
      <Suspense fallback={<Loader label="Loading shared generators" />}>
        <SharedGeneratorsCard worldId={worldId} isGm={isGm} />
      </Suspense>
    </ConnectionSection>
  );
}

/**
 * Spec 123 US3 (FR-035, research D8): the world's links to the outside, in
 * one place, for its Game Masters. Each section keeps its own rule: the lore
 * repository stays Owner-only, as every mutation behind it requires (spec
 * 034 FR-002); authoring tool grants are open to any Game Master (spec 031
 * FR-046). The world's assistant policy stays in its settings: assistants
 * are connected to a person's account, not to a world.
 *
 * Spec 125 T034 (research D10): while image generation and sharing are on,
 * the page is every member's. A member who is not a Game Master sees only
 * the shared generators; a Game Master sees them beside the rest.
 */
export function WorldConnectionsSection({ worldId }: { worldId: string }) {
  const { world, known } = useKnownWorld(worldId);
  const { isGm, role, loading: roleLoading } = useWorldRole(worldId, world);
  // FR-001: with the feature off, no Discord section at all.
  const discordOn = useFeatureFlag(FEATURE_DISCORD_COMPANION);
  const imageGenerationOn = useFeatureFlag(FEATURE_IMAGE_GENERATION);
  const connectionSharingOn = useFeatureFlag(FEATURE_CONNECTION_SHARING);
  const sharingOpen = imageGenerationOn && connectionSharingOn;

  if (!known || roleLoading) {
    return <Loader label="Loading connections" />;
  }
  if (!world) return null;
  // With sharing off the area is offered to Game Masters only; a Player
  // who types the address in is told, as on the settings page.
  if (!isGm) {
    if (!sharingOpen) return <GameMastersSideOfTheTable worldId={worldId} />;
    return (
      <div
        className="grid w-full max-w-5xl gap-10"
        data-testid="world-connections-member-page"
      >
        <SharedGeneratorsSection worldId={worldId} />
      </div>
    );
  }

  return (
    <div
      className="grid w-full max-w-5xl gap-10"
      data-testid="world-connections-page"
    >
      {discordOn ? (
        <ConnectionSection
          anchor={CONNECTIONS_ANCHORS.discord}
          title="Discord"
          description="The Discord server and channel this world speaks in: rolls made there, and what you choose to post."
        >
          <Suspense fallback={<Loader label="Loading Discord" />}>
            <WorldDiscordCard worldId={worldId} />
          </Suspense>
        </ConnectionSection>
      ) : null}

      {role === "Owner" ? (
        <ConnectionSection
          anchor={CONNECTIONS_ANCHORS.loreRepository}
          title="Lore repository"
          description="A git repository this world's lore is mirrored to, and read back from."
        >
          <LoreRepositoryCard worldId={worldId} />
        </ConnectionSection>
      ) : null}

      {sharingOpen ? <SharedGeneratorsSection worldId={worldId} isGm /> : null}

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
