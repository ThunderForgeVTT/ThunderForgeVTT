import { useMemo, useState, type ReactNode } from "react";
import { Navigate, useLocation, useNavigationType } from "react-router-dom";
import {
  SectionStream,
  type StreamSection,
} from "@thunderforge/ui/section-stream/SectionStream.tsx";
import { lazyNamed } from "@thunderforge/ui/section-stream/lazyNamed.ts";
import { SEO } from "@/components/seo/SEO";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useActorClaimGate } from "@/hooks/useActorClaimGate";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import type { WorldAreaId } from "@/layouts/world-frame/worldAreas";
import { movedSettingsAnchor } from "@/pages/world/connections/movedSettingsAnchor";
import { compendiumDestination } from "@/pages/world/destinations/oldCompendiumAddress";
import type { SeoConfig } from "@/types/seo";

const loadCompendium = () =>
  import("@/pages/world/compendium/CompendiumSections");

const WorldOverviewSection = lazyNamed(
  () => import("@/pages/world/overview/WorldOverviewSection"),
  "WorldOverviewSection",
);
const ScenesPage = lazyNamed(
  () => import("@/pages/world/scenes/ScenesPage"),
  "ScenesPage",
);
const PlayersPage = lazyNamed(
  () => import("@/pages/world/players/PlayersPage"),
  "PlayersPage",
);
const LoreSection = lazyNamed(loadCompendium, "LoreSection");
// Spec 105 US6: the other kinds are previews too; each has its own page.
const loadPreviews = () =>
  import("@/pages/world/destinations/CompendiumPreviews");
const NpcsPreview = lazyNamed(loadPreviews, "NpcsPreview");
const ItemsPreview = lazyNamed(loadPreviews, "ItemsPreview");
const BooksPreview = lazyNamed(loadPreviews, "BooksPreview");
const AbilitiesPreview = lazyNamed(loadPreviews, "AbilitiesPreview");
const RulesCoverageView = lazyNamed(
  () => import("@/pages/world/rules/RulesCoveragePage"),
  "RulesCoverageView",
);
const BroughtSection = lazyNamed(loadCompendium, "BroughtSection");
const ObjectivesSection = lazyNamed(
  () => import("@/pages/world/objectives/ObjectivesSection"),
  "ObjectivesSection",
);
const PlayerHome = lazyNamed(
  () => import("@/pages/world/home/PlayerHome"),
  "PlayerCharacterSection",
);
const PlayerCarry = lazyNamed(
  () => import("@/pages/world/home/PlayerHome"),
  "PlayerCarryArea",
);
const WorldSystemSettingsSection = lazyNamed(
  () => import("@/pages/world/settings/WorldSystemSettingsSection"),
  "WorldSystemSettingsSection",
);
const WorldConnectionsSection = lazyNamed(
  () => import("@/pages/world/connections/WorldConnectionsSection"),
  "WorldConnectionsSection",
);

export const worldSectionsPageSeo: SeoConfig = {
  title: "World",
  description:
    "Where the session starts, who is coming, and where the story left off.",
  canonicalPath: "/world",
  noindex: true,
};

/**
 * A world's home, at `/world/:id` and each of its sections' addresses:
 * Overview, Scenes, Players, the compendium's parts (`/compendium?tab=…`)
 * and, for those who run the world, System settings.
 *
 * These were six pages behind one sidebar (spec 100 US2 had already folded
 * staging into the Overview). They are now one page that scrolls, built the
 * way the admin portal is (`SectionStream`): every section keeps its
 * address, the address follows the scroll, and a section's code is fetched
 * only as it comes near. On a phone the sidebar is a strip of chips under
 * the app header instead of a block that pushed every page's content down.
 *
 * Kept from the Overview page: the actor-claim gate (spec 017 FR-001), run
 * when someone arrives on the Overview as before.
 *
 * Spec 105 US1: the world's frame (`WorldFrame`) now draws the heading, Play
 * and the navigation around this page and every other page of the world;
 * the stream here only reports which section is in view, and jumps when the
 * frame's navigation asks.
 */
export default function WorldSectionsPage() {
  const location = useLocation();
  const navigationType = useNavigationType();
  // Where the reader last arrived: every navigation but the address
  // following the scroll, which replaces.
  const [landed, setLanded] = useState({
    key: location.key,
    pathname: location.pathname,
  });
  if (location.key !== landed.key && navigationType !== "REPLACE") {
    setLanded({ key: location.key, pathname: location.pathname });
  }
  // Spec 105 US6 (T070): the compendium's kinds moved to pages of their
  // own, so arriving at a kind's old address opens its page. Only an
  // arrival: the address following the scroll replaces, and stays.
  const destination = compendiumDestination(location.pathname, location.search);
  if (destination && navigationType !== "REPLACE") {
    return <Navigate to={destination} replace />;
  }
  // Spec 123 FR-035: the lore repository and authoring tool grants moved
  // from the system settings to the Connections page; their old anchors
  // lead there.
  const moved = movedSettingsAnchor(location.pathname, location.hash);
  if (moved) {
    return <Navigate to={moved} replace />;
  }
  return <WorldSections landedOn={landed.pathname} />;
}

function WorldSections({ landedOn }: { landedOn: string }) {
  const {
    world,
    role,
    roleLoading,
    isGm,
    areas,
    registerStream,
    reportStreamActive,
  } = useWorldFrame();
  const id = world.id;

  // The claim gate guards landing on the Overview, as it guarded that page
  // (a lost claim sends the member to choose on their next visit there).
  const gateOnArrival = landedOn.replace(/\/$/, "") === `/world/${id}`;
  const { cleared: claimGateCleared, lookingAround } = useActorClaimGate(
    gateOnArrival ? id : "",
    world,
  );

  const sections = useMemo<StreamSection[]>(() => {
    // The system's word for abilities, as the navigation says it.
    const abilitiesNoun = (
      areas.find((candidate) => candidate.id === "abilities")?.label ??
      "abilities"
    ).toLowerCase();
    const render: Record<WorldAreaId, () => ReactNode> = {
      overview: () => (
        <WorldOverviewSection
          world={world}
          isGm={isGm}
          lookingAround={gateOnArrival && lookingAround}
          role={role}
          roleLoading={roleLoading}
        />
      ),
      scenes: () => <ScenesPage worldId={id} isGm={isGm} />,
      players: () => <PlayersPage worldId={id} isGm={isGm} />,
      npcs: () => (
        <NpcsPreview worldId={id} noun={isGm ? "NPCs" : "people you've met"} />
      ),
      lore: () => <LoreSection worldId={id} isGm={isGm} />,
      objectives: () => <ObjectivesSection worldId={id} isGm={isGm} />,
      items: () => <ItemsPreview worldId={id} />,
      books: () => <BooksPreview worldId={id} />,
      abilities: () => <AbilitiesPreview worldId={id} noun={abilitiesNoun} />,
      brought: () => <BroughtSection worldId={id} />,
      rules: () => <RulesCoverageView worldId={id} />,
      settings: () => <WorldSystemSettingsSection worldId={id} />,
      connections: () => <WorldConnectionsSection worldId={id} />,
      character: () => <PlayerHome world={world} />,
      carry: () => <PlayerCarry worldId={id} />,
    };
    return areas.map((area) => ({ ...area, render: render[area.id] }));
  }, [areas, world, id, isGm, role, roleLoading, gateOnArrival, lookingAround]);

  if (gateOnArrival && !claimGateCleared) {
    return <Loader label="Opening the world" />;
  }

  return (
    <>
      <SEO
        {...worldSectionsPageSeo}
        title={world.name}
        canonicalPath={`/world/${id}`}
      />
      <SectionStream
        sections={sections}
        externalNav
        handleRef={registerStream}
        onActiveChange={reportStreamActive}
        rememberScroll={`tf:world-home:${id}`}
      />
    </>
  );
}
