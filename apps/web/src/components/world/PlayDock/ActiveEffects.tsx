import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  endActiveEffect,
  getSceneEffects,
  type ActiveEffectRecord,
} from "@/api/saves";
import {
  startPlayPanelEventSync,
  subscribeToWorldEvents,
} from "@/engine/world/sync";

export interface ActiveEffectsProps {
  worldId: string;
  sceneId: string | null;
}

/** "until round 3", "until 14:05", or nothing when people end it. */
function endsText(effect: ActiveEffectRecord): string {
  if (effect.endsRound != null) return ` · until round ${effect.endsRound}`;
  if (effect.endsWallClock) {
    const at = new Date(`${effect.endsWallClock}Z`);
    return ` · until ${at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
  }
  return "";
}

/**
 * The effects running on the scene (spec 126 R9): who keeps each up, whether
 * by concentration, and until when. Whoever may end one is offered End.
 */
export function ActiveEffects({ worldId, sceneId }: ActiveEffectsProps) {
  const [effects, setEffects] = useState<ActiveEffectRecord[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(() => {
    if (!sceneId) return;
    getSceneEffects(sceneId)
      .then((all) => setEffects(all.filter((e) => e.active)))
      .catch(() => undefined);
  }, [sceneId]);

  useEffect(() => {
    reload();
  }, [reload]);

  useEffect(() => {
    return startPlayPanelEventSync(
      { onEffectChanged: () => reload() },
      subscribeToWorldEvents(worldId),
    );
  }, [worldId, reload]);

  if (effects.length === 0 && !error) return null;

  const end = async (effect: ActiveEffectRecord) => {
    setBusy(true);
    setError(null);
    try {
      await endActiveEffect(effect.id);
      reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Ending it failed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section
      aria-label="Active effects"
      data-testid="active-effects"
      className="grid gap-1"
    >
      <h3 className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
        Active effects
      </h3>
      <ul className="grid gap-1 text-sm">
        {effects.map((effect) => (
          <li
            key={effect.id}
            data-testid="active-effect"
            className="flex items-center justify-between gap-2"
          >
            <span>
              {effect.name}
              <span className="text-muted-foreground">
                {effect.caster ? ` · ${effect.caster.label}` : ""}
                {effect.concentration ? " · concentrating" : ""}
                {endsText(effect)}
              </span>
            </span>
            {effect.mayEnd ? (
              <Button
                type="button"
                size="sm"
                variant="secondary"
                disabled={busy}
                onClick={() => void end(effect)}
                aria-label={`End ${effect.name}`}
              >
                End
              </Button>
            ) : null}
          </li>
        ))}
      </ul>
      {error ? (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      ) : null}
    </section>
  );
}
