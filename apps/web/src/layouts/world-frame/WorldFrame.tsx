import { useMemo, useState } from "react";
import {
  Link,
  Outlet,
  useLocation,
  useNavigationType,
  useParams,
} from "react-router-dom";
import { SectionNav } from "@thunderforge/ui/section-nav/SectionNav.tsx";
import type { SectionStreamHandle } from "@thunderforge/ui/section-stream/SectionStream.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { WorldAppearance } from "@/appearance/WorldAppearance";
import { useWorldRole } from "@/hooks/useWorldRole";
import { useKnownWorld, WorldVisitContext } from "@/hooks/world-chrome-context";
import { useAbilityVocabulary } from "@/pages/world/compendium/CompendiumSections";
import { WorldFrameContext, type WorldFrameValue } from "./WorldFrameContext";
import { WorldFrameHeader } from "./WorldFrameHeader";
import {
  WORLD_NAV_GROUPS,
  areaForPath,
  worldAreas,
  type WorldAreaId,
} from "./worldAreas";

/** The home's addresses: each is a section of the one scrolling page. */
const HOME_PATHS = [
  "",
  "/scenes",
  "/players",
  "/compendium",
  "/settings/system",
];

let frameMounts = 0;

/**
 * Spec 105 US1: one frame around every page of a world, from its home to a
 * lore entry, an actor or an item. The header and the navigation stay
 * mounted while the reader moves between them, and the navigation marks the
 * area the page belongs to.
 *
 * On the home a nav click scrolls the stream to the section; anywhere else it
 * opens the home there. Coming Back to the home returns to the place the
 * reader left (the stream remembers it per history entry).
 *
 * Play and its join flow are not in the frame: play is the whole screen.
 */
export default function WorldFrame() {
  const location = useLocation();
  const navigationType = useNavigationType();
  // A new visit on every arrival but the address following the scroll,
  // which replaces. See `WorldVisitContext`. Counted here, above every page
  // of the world, so the frame's own reads refresh with them.
  const [visit, setVisit] = useState({ count: 0, key: location.key });
  if (location.key !== visit.key && navigationType !== "REPLACE") {
    setVisit({ count: visit.count + 1, key: location.key });
  }
  return (
    <WorldVisitContext.Provider value={visit.count}>
      <WorldFrameBody />
    </WorldVisitContext.Provider>
  );
}

function WorldFrameBody() {
  const { id = "" } = useParams();
  const location = useLocation();
  // Spec 101 FR-001: the world as last known, shown at once on the way
  // back and refreshed behind it.
  const { world, known } = useKnownWorld(id);
  const {
    role,
    isGm,
    managesContent,
    loading: roleLoading,
  } = useWorldRole(id, world);
  const vocabulary = useAbilityVocabulary(id, world?.gameSystemId);
  const [mountId] = useState(() => ++frameMounts);

  const base = `/world/${id}`;
  const path = location.pathname.replace(/\/$/, "");
  const onHome = HOME_PATHS.some((suffix) => path === `${base}${suffix}`);

  // A Player's settings section exists once they have asked for its address,
  // and then shows the Game Master's GIF; the server refuses every write.
  const [askedForSettings, setAskedForSettings] = useState<string | null>(null);
  if (path === `${base}/settings/system` && askedForSettings !== id) {
    setAskedForSettings(id);
  }

  const areas = useMemo(
    () =>
      worldAreas({
        worldId: id,
        isGm,
        managesContent,
        abilitiesLabel: vocabulary.umbrella.pluralLabel,
        playerAskedForSettings: askedForSettings === id,
      }),
    [id, isGm, managesContent, vocabulary, askedForSettings],
  );

  // The home's stream, while the home shows; set as a callback ref.
  const [stream, registerStream] = useState<SectionStreamHandle | null>(null);
  const [streamActive, setStreamActive] = useState<string | null>(null);
  const [pageArea, setPageArea] = useState<WorldAreaId | null>(null);

  const navItems = useMemo(
    () =>
      areas.map((area) =>
        area.destination ? { ...area, href: area.destination } : area,
      ),
    [areas],
  );

  const activeId = onHome
    ? streamActive
    : (pageArea ?? areaForPath(id, location.pathname));

  const value = useMemo<WorldFrameValue | null>(
    () =>
      world
        ? {
            world,
            role,
            roleLoading,
            isGm,
            managesContent,
            ownsWorld: role === "Owner",
            vocabulary,
            areas,
            registerStream,
            reportStreamActive: setStreamActive,
            setPageArea,
          }
        : null,
    [
      world,
      role,
      roleLoading,
      isGm,
      managesContent,
      vocabulary,
      areas,
      registerStream,
    ],
  );

  if (!known || roleLoading) {
    return <Loader fullScreen label="Opening the world" />;
  }

  if (!world || !value) {
    return (
      <main className="mx-auto grid w-full max-w-xl gap-4 p-6 py-16">
        <Card surface="stone" className="grid gap-3 p-8 text-center">
          <h1 className="text-2xl font-semibold">
            This world could not be opened.
          </h1>
          <p className="text-muted-foreground">
            The world may be missing, or your access does not permit viewing it.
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
    );
  }

  return (
    <WorldFrameContext.Provider value={value}>
      <WorldAppearance worldId={world.id}>
        <div
          className="mx-auto grid w-full max-w-(--page-max) grid-cols-[minmax(0,1fr)] gap-6 px-4 pb-10 sm:px-6 lg:px-8"
          data-testid="world-section-shell"
          data-frame-mount={mountId}
        >
          <WorldFrameHeader
            world={world}
            isGm={isGm}
            ownsWorld={value.ownsWorld}
          />
          <div className="flex flex-col items-stretch gap-6 lg:flex-row lg:items-start">
            <SectionNav
              items={navItems}
              groups={WORLD_NAV_GROUPS}
              activeId={activeId}
              onSelect={(areaId) => {
                const area = areas.find((a) => a.id === areaId);
                if (onHome && !area?.destination) stream?.jumpTo(areaId);
              }}
              navLabel="World navigation"
              navTestId="world-sidebar-nav"
              toggleTestId="world-sidebar-toggle"
              collapseStorageKey="tf:world-sidebar-collapsed"
            />
            <div className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)]">
              <Outlet />
            </div>
          </div>
        </div>
      </WorldAppearance>
    </WorldFrameContext.Provider>
  );
}
