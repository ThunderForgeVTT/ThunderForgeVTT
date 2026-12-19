/**
 * Spec 118 US7: a character's D&D Beyond link, beside the way in to an
 * import. With a link, **Resync from D&D Beyond** downloads the sheet again
 * and opens the review on what changed. The link can be changed or cleared
 * here; an import sets it.
 */
import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import {
  fetchActorDndBeyondLink,
  setActorDndBeyondLink,
} from "@/api/dndBeyond";
import { FEATURE_DNDBEYOND_IMPORT } from "@/api/featureFlags";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { mayEditActor } from "@/pages/world/actor/actorEditRight";
import type { WorldActorRecord } from "@/types/actor";
import { useSystemReadsSheets } from "./BringInSheetButton";
import { DndBeyondExportSteps } from "./DndBeyondExportSteps";

export function DndBeyondActorLink({
  worldId,
  actor,
}: {
  worldId: string;
  actor: Pick<WorldActorRecord, "id" | "gameSystemId" | "myPermissionLevel">;
}) {
  const navigate = useNavigate();
  const sheetOn = useFeatureFlag("feature.sheet_import");
  const on = useFeatureFlag(FEATURE_DNDBEYOND_IMPORT) && sheetOn;
  const reads = useSystemReadsSheets(on ? actor.gameSystemId : null);
  const may = on && reads && mayEditActor(actor);
  const [link, setLink] = useState<string | null | undefined>(undefined);
  const [editing, setEditing] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!may) return;
    let live = true;
    fetchActorDndBeyondLink(actor.id)
      .then((found) => live && setLink(found))
      .catch(() => live && setLink(null));
    return () => {
      live = false;
    };
  }, [may, actor.id]);

  if (!may || link === undefined) return null;

  const save = async (next: string | null) => {
    setProblem(null);
    try {
      setLink(await setActorDndBeyondLink(actor.id, next));
      setEditing(null);
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div className="grid min-w-0 gap-2" data-testid="actor-dndbeyond">
      {editing !== null ? (
        <div className="flex flex-wrap items-center gap-2">
          <Input
            aria-label="D&D Beyond link"
            className="min-w-0 flex-1"
            inputMode="url"
            value={editing}
            onChange={(e) => setEditing(e.target.value)}
            data-testid="actor-dndbeyond-link-input"
          />
          <Button
            size="sm"
            onClick={() => void save(editing.trim() || null)}
            data-testid="actor-dndbeyond-link-save"
          >
            Save
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>
            Cancel
          </Button>
        </div>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          {link ? (
            <>
              <a
                href={link}
                target="_blank"
                rel="noreferrer"
                className="text-sm underline [overflow-wrap:anywhere]"
                data-testid="actor-dndbeyond-link"
              >
                {link}
              </a>
              <Button
                size="sm"
                variant="secondary"
                onClick={() =>
                  navigate(
                    `/world/${worldId}/actor/${actor.id}/import?resync=1`,
                  )
                }
                data-testid="actor-dndbeyond-resync"
              >
                Resync from D&amp;D Beyond
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void save(null)}
                data-testid="actor-dndbeyond-link-clear"
              >
                Clear link
              </Button>
            </>
          ) : null}
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setEditing(link ?? "")}
            data-testid="actor-dndbeyond-link-edit"
          >
            {link ? "Change link" : "Add a D&D Beyond link"}
          </Button>
        </div>
      )}
      {problem ? (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      ) : null}
      {editing !== null || !link ? <DndBeyondExportSteps /> : null}
    </div>
  );
}
