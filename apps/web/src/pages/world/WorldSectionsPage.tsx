import { useMemo, useState, type ReactNode } from "react";
import { useLocation, useNavigationType } from "react-router-dom";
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
const NpcsSection = lazyNamed(loadCompendium, "NpcsSection");
const LoreSection = lazyNamed(loadCompendium, "LoreSection");
const ItemsSection = lazyNamed(loadCompendium, "ItemsSection");
const BooksSection = lazyNamed(loadCompendium, "BooksSection");
const AbilitiesSection = lazyNamed(loadCompendium, "AbilitiesSection");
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
  return <WorldSections landedOn={landed.pathname} />;
}

function WorldSections({ landedOn }: { landedOn: string }) {
  const {
    world,
    role,
    roleLoading,
    isGm,
    managesContent,
    ownsWorld,
    vocabulary,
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
        <NpcsSection
          worldId={id}
          isGm={isGm}
          gameSystemId={world.gameSystemId}
        />
      ),
      lore: () => <LoreSection worldId={id} isGm={isGm} />,
      objectives: () => <ObjectivesSection worldId={id} isGm={isGm} />,
      items: () => <ItemsSection worldId={id} isGm={isGm} />,
      books: () => (
        <BooksSection
          worldId={id}
          managesBooks={managesContent}
          isOwner={ownsWorld}
        />
      ),
      abilities: () => (
        <AbilitiesSection worldId={id} isGm={isGm} vocabulary={vocabulary} />
      ),
      brought: () => <BroughtSection worldId={id} />,
      settings: () => <WorldSystemSettingsSection worldId={id} />,
      character: () => <PlayerHome world={world} />,
      carry: () => <PlayerCarry worldId={id} />,
    };
    return areas.map((area) => ({ ...area, render: render[area.id] }));
  }, [
    areas,
    world,
    id,
    isGm,
    role,
    roleLoading,
    managesContent,
    ownsWorld,
    vocabulary,
    gateOnArrival,
    lookingAround,
  ]);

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
