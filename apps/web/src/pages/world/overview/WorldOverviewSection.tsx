import { createElement } from "react";
import { Link } from "react-router-dom";
import {
  interfacePackLabel,
  useInterfacePacks,
} from "@/appearance/interface-pack-label";
import { CampaignSettingsPanel } from "@/components/campaign/CampaignSettingsPanel";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Panel } from "@thunderforge/ui/panel/Panel.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { AboutThisTable } from "@/components/world/AboutThisTable";
import { SessionNotesPanel } from "@/components/world/SessionNotesPanel/SessionNotesPanel";
import { SessionSetupInviteLink } from "@/components/world/SessionSetupInviteLink";
import { PlayersRecapPanel } from "@/pages/world/home/PlayersRecapPanel";
import { ViewAsControl } from "@/pages/world/home/ViewAsControl";
import { useAuth } from "@/hooks/useAuth";
import { useWorldRole } from "@/hooks/useWorldRole";
import {
  useKnownWorld,
  useRememberWorldChrome,
} from "@/hooks/world-chrome-context";

type KnownWorld = NonNullable<ReturnType<typeof useKnownWorld>["world"]>;
import { IN_DEMO } from "@/lib/demoBuild";
import { reachedThroughAdminAccess } from "@/pages/world/adminAccess";
import { WorldAtAGlance } from "@/pages/world/components/WorldAtAGlance";
import { PartyStrip } from "@/pages/world/overview/PartyStrip";
import { SceneStrip } from "@/pages/world/overview/SceneStrip";
import { useSceneHeadlines } from "@/pages/world/overview/sceneStrip";
import { resolvePanel } from "@/panels/systemPanels";

export interface WorldOverviewSectionProps {
  world: KnownWorld;
  isGm: boolean;
  /** A member who has not chosen a character, looking around first. */
  lookingAround: boolean;
  /** How this person reached the world, for the administrator notice. */
  role: ReturnType<typeof useWorldRole>["role"];
  roleLoading: boolean;
}

/**
 * The Overview section of a world's page (`WorldSectionsPage`): where the
 * session starts, who is coming, and where the story left off.
 */
export function WorldOverviewSection({
  world,
  isGm,
  lookingAround,
  role,
  roleLoading,
}: WorldOverviewSectionProps) {
  const { isAdmin, user } = useAuth();
  const remember = useRememberWorldChrome();
  const packs = useInterfacePacks();
  const scenes = useSceneHeadlines(world.id);

  /** Whatever the world's system contributes here, if anything. */
  const SystemPanel = resolvePanel(world.gameSystemId ?? null, "world-staging");

  const setNotes = (notes: string) => {
    remember(world.id, { world: { ...world, sessionNotes: notes } });
  };

  return (
    <div className="grid w-full gap-6" data-testid="world-staging-page">
      {lookingAround ? (
        <Card
          surface="stone"
          className="flex flex-wrap items-center justify-between gap-3 p-4"
          data-testid="world-choose-character"
        >
          <p>You have not chosen a character in this world yet.</p>
          <Button asChild icon="actors">
            <Link to={`/world/${world.id}/actor-select`}>
              Choose your character
            </Link>
          </Button>
        </Card>
      ) : null}

      {reachedThroughAdminAccess({ isAdmin, role, roleLoading }) ? (
        <StatusBadge variant="warning" data-testid="world-admin-access-warning">
          You are viewing this world through administrator access.
        </StatusBadge>
      ) : null}

      {/* Spec 100 US3: where we start, who is coming, and where we
              left off — the three things a table settles before it plays. */}
      <SceneStrip
        worldId={world.id}
        isGm={isGm}
        activeSceneId={world.activeSceneId}
        scenes={scenes}
      />

      <div
        className="grid items-start gap-6 xl:grid-cols-2"
        data-testid="world-dashboard-grid"
      >
        <div className="grid min-w-0 content-start gap-6">
          <PartyStrip
            worldId={world.id}
            runsWorld={isGm}
            canInvite={!IN_DEMO}
          />
          {/* Spec 074 FR-013: the demo's world has no one to invite. */}
          {isGm && !IN_DEMO ? (
            <Panel
              variant="stone"
              className="grid gap-2 rounded-xl border border-border"
            >
              <SessionSetupInviteLink worldId={world.id} />
            </Panel>
          ) : null}
          {isGm && !IN_DEMO ? (
            <Panel variant="stone" className="rounded-xl border border-border">
              <ViewAsControl worldId={world.id} />
            </Panel>
          ) : null}
        </div>

        {/* Beside the party from `xl`, under it below: catching up on
                where things left off is read next to who is coming. Spec 105
                (FR-018): players read the recap the Game Master writes for
                them; the Game Master's own notes are theirs alone. */}
        <div className="grid min-w-0 content-start gap-6">
          {/* A player reads the recap at the top of their own home. */}
          {isGm ? (
            <PlayersRecapPanel
              world={world}
              isGm={isGm}
              onSaved={(patch) =>
                remember(world.id, { world: { ...world, ...patch } })
              }
            />
          ) : null}
          {isGm ? (
            <Panel
              variant="parchment"
              className="rounded-xl border border-border"
              data-testid="session-notes-panel"
            >
              <h3 className="mb-3 text-lg font-semibold">
                Your notes{" "}
                <span className="text-sm font-normal text-muted-foreground">
                  (only you see these)
                </span>
              </h3>
              <SessionNotesPanel
                worldId={world.id}
                notes={world.sessionNotes ?? null}
                isGm={isGm}
                onSaved={setNotes}
              />
            </Panel>
          ) : null}
        </div>

        {/* The world by its figures (spec 088), and its settings. */}
        <div className="grid min-w-0 content-start gap-6">
          <WorldAtAGlance worldId={world.id} />
          <Card surface="parchment" className="grid gap-3 p-6">
            <h3 className="text-lg font-semibold">This table</h3>
            <dl className="grid grid-cols-2 gap-4 text-sm">
              <div>
                <dt className="text-xs text-muted-foreground">Game system</dt>
                <dd className="font-medium">
                  {isGm ? (
                    <Link
                      to={`/world/${world.id}/settings/system`}
                      className="underline underline-offset-2 hover:text-primary"
                      data-testid="world-system-settings-link"
                    >
                      {world.gameSystemId ?? "Not yet assigned"} — manage
                    </Link>
                  ) : (
                    (world.gameSystemId ?? "Not yet assigned")
                  )}
                </dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">
                  Interface pack
                </dt>
                <dd className="font-medium">
                  {interfacePackLabel(world.interfacePackId, packs)}
                </dd>
              </div>
            </dl>
          </Card>
        </div>

        {/* Spec 018 US7 lives here, but this page does not know whose it
                is: a pack fills the `world-staging` slot, or nothing does. */}
        {SystemPanel ? (
          <div className="min-w-0 xl:col-span-2">
            {createElement(SystemPanel, {
              worldId: world.id,
              world,
              isGm,
              currentUserId: user?.id,
            })}
          </div>
        ) : null}

        {/* A Player is shown a GIF on the settings page, so what they may
                read there — the licence, the table's settings, the pause
                history — is read here instead. */}
        {!isGm ? (
          <div className="min-w-0 xl:col-span-2">
            <AboutThisTable world={world} />
          </div>
        ) : null}

        {/* The campaign's switches are the Game Master's; every write
                behind them is `is_dm_of_world` on the server. */}
        {isGm ? (
          <div className="min-w-0">
            <CampaignSettingsPanel worldId={world.id} />
          </div>
        ) : null}
      </div>
    </div>
  );
}
