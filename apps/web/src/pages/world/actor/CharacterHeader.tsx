/**
 * Spec 120 FR-006: the character page's header. The name, then one line
 * saying what the character is (kind, who plays it, its system), then the
 * mode control and the page's actions. No label above the name: the meta
 * line under it says the same thing in a sentence.
 */
import { useEffect, useState, type ReactNode } from "react";
import { listGameSystems, titleFor } from "@/api/gameSystems";
import { AiAssistedTag } from "@thunderforge/ui/ai-assisted-tag.tsx";
import type { AiAssistedTagData } from "@thunderforge/ui/ai-assisted-label.ts";
import type { WorldActorRecord } from "@/types/actor";

/** Installed systems, read once per page load. */
let systemsOnce: ReturnType<typeof listGameSystems> | null = null;

function useSystemTitle(id: string | null | undefined): string | null {
  const [title, setTitle] = useState<{ id: string; title: string } | null>(
    null,
  );
  useEffect(() => {
    if (!id) return;
    let live = true;
    systemsOnce ??= listGameSystems();
    systemsOnce
      .then(
        (found) => live && setTitle({ id, title: titleFor(found.systems, id) }),
      )
      .catch(() => {
        systemsOnce = null;
        if (live) setTitle({ id, title: id });
      });
    return () => {
      live = false;
    };
  }, [id]);
  if (!id) return null;
  return title?.id === id ? title.title : id;
}

export function CharacterHeader({
  actor,
  aiAssisted,
  modeSwitch,
  actions,
}: {
  actor: WorldActorRecord;
  aiAssisted: AiAssistedTagData | null;
  modeSwitch: ReactNode;
  actions: ReactNode;
}) {
  const system = useSystemTitle(actor.gameSystemId);
  const meta = [
    actor.isNpc ? "Non-player character" : "Player character",
    actor.claimedBy ? `played by ${actor.claimedBy.username}` : null,
    system,
  ].filter((part): part is string => !!part);

  return (
    <header
      className="flex flex-wrap items-end justify-between gap-x-6 gap-y-3 border-b border-border pb-4"
      data-testid="actor-header"
    >
      <div className="grid min-w-0 gap-1">
        <h1 className="text-2xl font-semibold text-balance [overflow-wrap:anywhere] sm:text-3xl">
          {actor.label}
        </h1>
        <p className="text-sm text-muted-foreground" data-testid="actor-meta">
          {meta.join(" · ")}
        </p>
        {aiAssisted ? (
          <AiAssistedTag tag={aiAssisted} className="mt-1" />
        ) : null}
      </div>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {modeSwitch}
        {actions}
      </div>
    </header>
  );
}
