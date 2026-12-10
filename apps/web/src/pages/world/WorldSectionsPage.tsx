import { useMemo, useState } from "react";
import {
  Link,
  useLocation,
  useNavigate,
  useNavigationType,
  useParams,
} from "react-router-dom";
import { deleteWorld } from "@/api/world";
import { getResumeSceneName } from "@/api/worldStatistics";
import { WorldAppearance } from "@/appearance/WorldAppearance";
import {
  SectionStream,
  type StreamSection,
} from "@thunderforge/ui/section-stream/SectionStream.tsx";
import { lazyNamed } from "@thunderforge/ui/section-stream/lazyNamed.ts";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { PlayPausedBanner } from "@/components/world/PlayPausedBanner";
import { useActorClaimGate } from "@/hooks/useActorClaimGate";
import { useWorldRole } from "@/hooks/useWorldRole";
import {
  useKnownWorld,
  useRememberWorldChrome,
  useWorldChrome,
  WorldVisitContext,
} from "@/hooks/world-chrome-context";
import { IN_DEMO } from "@/lib/demoBuild";
import { useAbilityVocabulary } from "@/pages/world/compendium/CompendiumSections";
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

const NAV_GROUPS = [
  { key: "main" },
  { key: "admin", label: "Admin", testId: "world-nav-admin" },
] as const;

/**
 * A world's page, at `/world/:id` and each of its sections' addresses:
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
 * when someone arrives on the Overview as before, and deleting the world,
 * which is the Owner's alone. Play stays the page's first action.
 *
 * A Player sees System settings only by asking for its address, and then
 * sees the Game Master's GIF (`GameMastersSideOfTheTable`), as before; the
 * server refuses every write regardless.
 */
export default function WorldSectionsPage() {
  const location = useLocation();
  const navigationType = useNavigationType();
  // A new visit on every arrival but the address following the scroll,
  // which replaces. See `WorldVisitContext`.
  const [visit, setVisit] = useState({
    count: 0,
    key: location.key,
    pathname: location.pathname,
  });
  if (location.key !== visit.key && navigationType !== "REPLACE") {
    setVisit({
      count: visit.count + 1,
      key: location.key,
      pathname: location.pathname,
    });
  }
  return (
    <WorldVisitContext.Provider value={visit.count}>
      <WorldSections landedOn={visit.pathname} />
    </WorldVisitContext.Provider>
  );
}

function WorldSections({ landedOn }: { landedOn: string }) {
  const navigate = useNavigate();
  const { id = "" } = useParams();
  // Spec 101 FR-001: the world as last known, shown at once on the way
  // back and refreshed behind it.
  const { world, known } = useKnownWorld(id);
  const remember = useRememberWorldChrome();
  const {
    role,
    isGm,
    managesContent,
    loading: roleLoading,
  } = useWorldRole(id, world);
  const vocabulary = useAbilityVocabulary(id, world?.gameSystemId);
  const scene = useWorldChrome(id, "resumeScene", getResumeSceneName);

  // The claim gate guards landing on the Overview, as it guarded that page
  // (a lost claim sends the member to choose on their next visit there). A
  // Player's settings section exists once they have asked for its address.
  const landed = landedOn.replace(/\/$/, "");
  const gateOnArrival = landed === `/world/${id}`;
  const [askedForSettings, setAskedForSettings] = useState<string | null>(null);
  if (landed === `/world/${id}/settings/system` && askedForSettings !== id) {
    setAskedForSettings(id);
  }
  const playerAskedForSettings = askedForSettings === id;

  const { cleared: claimGateCleared, lookingAround } = useActorClaimGate(
    gateOnArrival ? id : "",
    world,
  );

  const [failure, setFailure] = useState<{ id: string; text: string } | null>(
    null,
  );
  const status = failure?.id === id ? failure.text : null;
  const [isDeleting, setIsDeleting] = useState(false);
  // Deleting ends the world for everyone, so it is the Owner's alone — the
  // same line `deleteWorld` draws on the server (`is_owner_of_world`).
  const ownsWorld = role === "Owner";

  const handleDelete = async () => {
    if (!world || isDeleting) return;
    if (!window.confirm(`Delete '${world.name}' and its related records?`)) {
      return;
    }
    setIsDeleting(true);
    setFailure(null);
    try {
      await deleteWorld(world.id);
      remember(id, { world: null });
      void navigate("/worlds");
    } catch (error) {
      setFailure({
        id,
        text:
          error instanceof Error ? error.message : "Failed to delete world.",
      });
      setIsDeleting(false);
    }
  };

  const sections = useMemo<StreamSection[]>(() => {
    if (!world) return [];
    const base = `/world/${id}`;
    const compendium = (tab: string) => `${base}/compendium?tab=${tab}`;
    const list: (StreamSection | false)[] = [
      {
        id: "overview",
        href: base,
        label: "Overview",
        icon: "compass",
        navTestId: "world-nav-overview",
        description:
          "Where the session starts, who is coming, and where the story left off.",
        render: () => (
          <WorldOverviewSection
            world={world}
            isGm={isGm}
            lookingAround={gateOnArrival && lookingAround}
            role={role}
            roleLoading={roleLoading}
          />
        ),
      },
      {
        id: "scenes",
        href: `${base}/scenes`,
        label: "Scenes",
        icon: "map",
        navTestId: "world-nav-scenes",
        description: isGm
          ? "Create scenes, import maps, write summaries, and control what players can see."
          : "Browse the maps the GM has made visible.",
        render: () => <ScenesPage worldId={id} isGm={isGm} />,
      },
      {
        id: "players",
        href: `${base}/players`,
        label: "Players",
        icon: "actors",
        navTestId: "world-nav-players",
        description: isGm
          ? "See who's playing what character, invite players, and manage roles and membership."
          : "See who's playing what character in this world.",
        render: () => <PlayersPage worldId={id} isGm={isGm} />,
      },
      {
        id: "npcs",
        href: compendium("npcs"),
        label: "NPCs",
        icon: "skull",
        navTestId: "world-nav-npcs",
        description: "The characters this table meets along the way.",
        render: () => (
          <NpcsSection
            worldId={id}
            isGm={isGm}
            gameSystemId={world.gameSystemId}
          />
        ),
      },
      {
        id: "lore",
        href: compendium("lore"),
        label: "Lore",
        icon: "quill",
        navTestId: "world-nav-lore",
        description: "What is written about this world.",
        render: () => <LoreSection worldId={id} isGm={isGm} />,
      },
      {
        id: "items",
        href: compendium("items"),
        label: "Items",
        icon: "inventory",
        navTestId: "world-nav-items",
        description: "Equipment and treasure, and what each costs.",
        render: () => <ItemsSection worldId={id} isGm={isGm} />,
      },
      {
        id: "books",
        href: compendium("books"),
        label: "Books",
        icon: "quill",
        navTestId: "world-nav-books",
        description: "The books this table is running, and what is in them.",
        render: () => (
          <BooksSection
            worldId={id}
            managesBooks={managesContent}
            isOwner={ownsWorld}
          />
        ),
      },
      {
        id: "abilities",
        href: compendium("abilities"),
        // FR-003 (spec 033): the system's word for the concept, not ours.
        label: vocabulary.umbrella.pluralLabel,
        icon: "spells",
        navTestId: "world-nav-abilities",
        render: () => (
          <AbilitiesSection worldId={id} isGm={isGm} vocabulary={vocabulary} />
        ),
      },
      // Spec 048 US3: for whoever manages the world's content.
      managesContent && {
        id: "brought",
        href: compendium("brought"),
        label: "Brought by players",
        icon: "actors",
        navTestId: "world-nav-brought",
        description:
          "What players brought in on their sheets, waiting to be adopted into this world.",
        render: () => <BroughtSection worldId={id} />,
      },
      (isGm || playerAskedForSettings) && {
        id: "settings",
        href: `${base}/settings/system`,
        label: "System settings & license",
        title: "System settings",
        icon: "settings",
        group: isGm ? "admin" : "main",
        navTestId: "world-nav-system-settings",
        description: isGm
          ? "What this world runs on, how it looks at the table, and who may add to it."
          : undefined,
        render: () => <WorldSystemSettingsSection worldId={id} />,
      },
    ];
    return list.filter((section): section is StreamSection => !!section);
  }, [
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
    playerAskedForSettings,
  ]);

  if (!known || roleLoading || (gateOnArrival && world && !claimGateCleared)) {
    return <Loader fullScreen label="Opening the world" />;
  }

  const seo = (
    <SEO
      {...worldSectionsPageSeo}
      title={world ? world.name : worldSectionsPageSeo.title}
      canonicalPath={id ? `/world/${id}` : worldSectionsPageSeo.canonicalPath}
    />
  );

  if (!world) {
    return (
      <>
        {seo}
        <main className="mx-auto grid w-full max-w-xl gap-4 p-6 py-16">
          {status ? <StatusBadge variant="danger">{status}</StatusBadge> : null}
          <Card surface="stone" className="grid gap-3 p-8 text-center">
            <h1 className="text-2xl font-semibold">
              This world could not be opened.
            </h1>
            <p className="text-muted-foreground">
              The world may be missing, or your access does not permit viewing
              it.
            </p>
            <Button
              asChild
              variant="secondary"
              icon="arrow-left"
              className="mx-auto"
            >
              <Link to="/worlds">Return to archive</Link>
            </Button>
          </Card>
        </main>
      </>
    );
  }

  const header = (
    <div className="grid grid-cols-[minmax(0,1fr)] gap-4">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          <h1 className="text-3xl font-semibold">{world.name}</h1>
          {world.description ? (
            <p className="mt-1 max-w-[75ch] text-muted-foreground">
              {world.description}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {/* Spec 074 FR-013: the demo has the one world, kept in this
              browser; deleting worlds is an instance's business. */}
          {IN_DEMO || !ownsWorld ? null : (
            <Button
              data-testid="world-delete"
              variant="danger"
              icon="skull"
              onClick={() => void handleDelete()}
              disabled={isDeleting}
            >
              {isDeleting ? "Deleting..." : "Delete world"}
            </Button>
          )}
          {isGm ? (
            <Button
              asChild
              variant="secondary"
              icon="settings"
              data-testid="world-manage-settings"
            >
              <Link to={`/world/${world.id}/settings/system`}>
                Manage settings
              </Link>
            </Button>
          ) : null}
          {/* Spec 100 US3.4: Play names the scene it resumes in. */}
          <Button
            asChild
            variant="primary"
            size="lg"
            icon="spark"
            className="h-auto min-h-9 max-w-full min-w-0 shrink py-2 text-left whitespace-normal"
            data-testid="play-button"
          >
            <Link to={`/world/${world.id}/play`}>
              {/* Spec 104: a long scene name wraps rather than making the
                  page scroll sideways. */}
              <span className="min-w-0">
                {scene ? `Resume in ${scene}` : "Play"}
              </span>
            </Link>
          </Button>
        </div>
      </div>
      {status ? <StatusBadge variant="danger">{status}</StatusBadge> : null}
      {/* Spec 051 US5: every member who lands here is told that play is
          paused, and since when. */}
      <PlayPausedBanner worldId={world.id} />
    </div>
  );

  return (
    <>
      {seo}
      <WorldAppearance worldId={world.id}>
        <div
          className="mx-auto w-full max-w-(--page-max) px-4 sm:px-6 lg:px-8"
          data-testid="world-section-shell"
        >
          <SectionStream
            sections={sections}
            header={header}
            groups={NAV_GROUPS}
            navLabel="World navigation"
            navTestId="world-sidebar-nav"
            toggleTestId="world-sidebar-toggle"
            collapseStorageKey="tf:world-sidebar-collapsed"
          />
        </div>
      </WorldAppearance>
    </>
  );
}
