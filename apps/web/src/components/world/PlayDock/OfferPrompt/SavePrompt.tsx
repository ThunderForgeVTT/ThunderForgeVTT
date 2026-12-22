import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  answerSaveModifier,
  getSceneSaves,
  rollSave,
  type SaveRecord,
} from "@/api/saves";
import {
  startPlayPanelEventSync,
  subscribeToWorldEvents,
} from "@/engine/world/sync";
import { abilityName } from "../AttackLog/saveText";

export interface SavePromptProps {
  worldId: string;
  sceneId: string | null;
}

/**
 * "Roll your save" (spec 126 R7), and a Game Master's "give a modifier" for a
 * creature whose sheet has none. Shown to whoever the server says may act on
 * the save (`mayRoll`, `mayAnswer`); the server rolls either way.
 */
export function SavePrompt({ worldId, sceneId }: SavePromptProps) {
  const [saves, setSaves] = useState<SaveRecord[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [modifiers, setModifiers] = useState<Record<string, string>>({});

  const reload = useCallback(() => {
    if (!sceneId) return;
    getSceneSaves(sceneId)
      .then((page) => setSaves(page.filter((s) => s.mayRoll || s.mayAnswer)))
      .catch(() => undefined);
  }, [sceneId]);

  useEffect(() => {
    reload();
  }, [reload]);

  useEffect(() => {
    return startPlayPanelEventSync(
      { onSaveMade: () => reload(), onEffectChanged: () => reload() },
      subscribeToWorldEvents(worldId),
    );
  }, [worldId, reload]);

  const act = async (save: SaveRecord, run: () => Promise<unknown>) => {
    setBusy(save.id);
    setError(null);
    try {
      await run();
      setSaves((current) => current.filter((s) => s.id !== save.id));
    } catch (err) {
      setError(err instanceof Error ? err.message : "The save failed");
      reload();
    } finally {
      setBusy(null);
    }
  };

  if (saves.length === 0 && !error) return null;

  return (
    <section
      aria-label="Saves waiting"
      className="pointer-events-auto grid gap-2 rounded-lg border border-sky-500/60 bg-background/95 p-2 text-sm shadow-lg backdrop-blur"
    >
      <ul className="grid gap-2">
        {saves.map((save) => {
          const what = `${save.target.label}: ${abilityName(save.ability)} save against ${save.sourceName}, DC ${save.dc}`;
          if (save.mayRoll) {
            return (
              <li
                key={save.id}
                data-testid="roll-your-save"
                className="grid gap-1"
              >
                <span>{what}</span>
                {save.reminders.length > 0 ? (
                  <span className="text-xs text-muted-foreground">
                    Remember: {save.reminders.join("; ")}
                  </span>
                ) : null}
                <Button
                  type="button"
                  size="sm"
                  disabled={busy !== null}
                  onClick={() => void act(save, () => rollSave(save.id))}
                >
                  Roll
                </Button>
              </li>
            );
          }
          const value = modifiers[save.id] ?? "";
          return (
            <li
              key={save.id}
              data-testid="save-modifier-prompt"
              className="grid gap-1"
            >
              <span>{what}: its sheet has no modifier for this save.</span>
              <div className="flex gap-2">
                <label className="flex items-center gap-1 text-xs">
                  Modifier
                  <input
                    type="number"
                    className="w-16 rounded border border-border bg-background px-1"
                    value={value}
                    onChange={(e) =>
                      setModifiers((m) => ({ ...m, [save.id]: e.target.value }))
                    }
                  />
                </label>
                <Button
                  type="button"
                  size="sm"
                  disabled={busy !== null || value.trim() === ""}
                  onClick={() =>
                    void act(save, () =>
                      answerSaveModifier(save.id, Number.parseInt(value, 10)),
                    )
                  }
                >
                  Roll with it
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
      {error ? (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      ) : null}
    </section>
  );
}
