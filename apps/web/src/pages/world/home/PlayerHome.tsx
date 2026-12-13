import { usePlayerFocus } from "@/hooks/usePlayerFocus";
import { useRememberWorldChrome } from "@/hooks/world-chrome-context";
import { PlayerCarrySection } from "@/pages/world/home/PlayerCarrySection";
import { PlayerCharacterCard } from "@/pages/world/home/PlayerCharacterCard";
import { PlayersRecapPanel } from "@/pages/world/home/PlayersRecapPanel";
import { KnowledgeList } from "@/pages/world/reveals/KnowledgeList";
import type { WorldRecord } from "@/types/world";

/**
 * Spec 105 US3 (FR-016, FR-018): the top of a player's home. Who they are
 * playing, then what the Game Master wrote about last time.
 */
export function PlayerCharacterSection({ world }: { world: WorldRecord }) {
  const { characters, focus, choose } = usePlayerFocus(world.id);
  const remember = useRememberWorldChrome();
  return (
    <div className="grid gap-6">
      <div
        className="grid items-start gap-6 xl:grid-cols-2"
        data-testid="player-home"
      >
        <PlayerCharacterCard
          worldId={world.id}
          characters={characters}
          focus={focus}
          onChoose={choose}
        />
        <PlayersRecapPanel
          world={world}
          isGm={false}
          onSaved={(patch) =>
            remember(world.id, { world: { ...world, ...patch } })
          }
        />
      </div>
      {focus ? (
        <KnowledgeList
          worldId={world.id}
          actorId={focus.id}
          actorLabel={focus.label}
        />
      ) : null}
    </div>
  );
}

/** Spec 105 US3: what the focused character carries. */
export function PlayerCarryArea({ worldId }: { worldId: string }) {
  const { focus, loading } = usePlayerFocus(worldId);
  if (loading) return null;
  return <PlayerCarrySection worldId={worldId} focus={focus} />;
}
