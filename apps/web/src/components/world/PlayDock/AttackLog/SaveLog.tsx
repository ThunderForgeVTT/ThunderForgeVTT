import { useCallback, useEffect, useState } from "react";
import {
  getSceneEffects,
  getSceneSaves,
  type ActiveEffectRecord,
  type SaveRecord,
} from "@/api/saves";
import {
  startPlayPanelEventSync,
  subscribeToWorldEvents,
} from "@/engine/world/sync";
import { cn } from "@/lib/utils";
import { effectEndedText, reasonText, saveText } from "./saveText";

/** How many of the scene's latest saves and endings the table sees. */
export const SAVE_LOG_LENGTH = 6;

export interface SaveLogProps {
  worldId: string;
  sceneId: string | null;
}

/**
 * Every seat sees the scene's saves and the effects that ended (spec 126
 * US2, FR-005, O2), beside the attack log and for the same reason: a save
 * has to reach a player looking at nothing. Events 50 and 51 carry ids
 * only; the lists are re-read, built by the server for this viewer, so a
 * hidden save never reaches a player.
 */
export function SaveLog({ worldId, sceneId }: SaveLogProps) {
  const [saves, setSaves] = useState<SaveRecord[]>([]);
  const [ended, setEnded] = useState<ActiveEffectRecord[]>([]);

  const reload = useCallback(() => {
    if (!sceneId) return;
    getSceneSaves(sceneId)
      .then((page) => setSaves(page.slice(0, SAVE_LOG_LENGTH)))
      .catch(() => undefined);
    getSceneEffects(sceneId)
      .then((page) =>
        setEnded(page.filter((e) => !e.active).slice(0, SAVE_LOG_LENGTH)),
      )
      .catch(() => undefined);
  }, [sceneId]);

  useEffect(() => {
    reload();
  }, [reload]);

  useEffect(() => {
    return startPlayPanelEventSync(
      {
        onSaveMade: () => reload(),
        onEffectChanged: () => reload(),
      },
      subscribeToWorldEvents(worldId),
    );
  }, [worldId, reload]);

  const shownSaves = saves.filter((s) => s.sceneId === sceneId);
  const shownEnded = ended.filter((e) => e.sceneId === sceneId);
  if (shownSaves.length === 0 && shownEnded.length === 0) return null;

  return (
    <section
      aria-label="Saves"
      data-testid="save-log"
      className="pointer-events-none grid gap-1 rounded-lg border border-border bg-background p-2 text-xs shadow-lg"
    >
      <h2 className="text-[0.65rem] font-semibold tracking-widest text-muted-foreground uppercase">
        Saves
      </h2>
      <ol className="grid gap-1">
        {shownEnded.map((effect) => (
          <li
            key={`effect-${effect.id}`}
            data-testid="effect-ended-entry"
            data-effect-id={effect.id}
            className="rounded border border-border/60 px-2 py-1 text-muted-foreground"
          >
            {effectEndedText(effect)}
          </li>
        ))}
        {shownSaves.map((save) => (
          <li
            key={save.id}
            data-testid="save-entry"
            data-save-id={save.id}
            data-outcome={save.outcome ?? save.status}
            className="grid gap-0.5 rounded border border-border/60 px-2 py-1"
          >
            <span className="font-medium">
              {save.target.label}
              <span className="text-muted-foreground">
                {" "}
                · {save.sourceName}
              </span>
            </span>
            <span
              className={cn(
                "tabular-nums",
                save.outcome === "SUCCESS" &&
                  "text-emerald-700 dark:text-emerald-400",
                save.outcome === "FAILURE" && "text-red-700 dark:text-red-400",
              )}
            >
              {saveText(save)}
            </span>
            {save.reasons.length > 0 ? (
              <span className="text-amber-700 dark:text-amber-400">
                {save.reasons.map(reasonText).join(", ")}
              </span>
            ) : null}
            {save.reminders.length > 0 ? (
              <span className="text-muted-foreground">
                Remember: {save.reminders.join("; ")}
              </span>
            ) : null}
            {save.ruling ? (
              <span className="text-muted-foreground">
                The table decides: {save.ruling}
              </span>
            ) : null}
          </li>
        ))}
      </ol>
    </section>
  );
}
