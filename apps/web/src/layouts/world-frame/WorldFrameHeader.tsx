import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { deleteWorld } from "@/api/world";
import { getResumeSceneName } from "@/api/worldStatistics";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { PlayPausedBanner } from "@/components/world/PlayPausedBanner";
import {
  useRememberWorldChrome,
  useWorldChrome,
} from "@/hooks/world-chrome-context";
import { IN_DEMO } from "@/lib/demoBuild";
import type { WorldFrameValue } from "./WorldFrameContext";

/**
 * The world's name, what it is, and Play, above every page of the world
 * (spec 105 FR-002). Deleting the world is the Owner's alone, the same line
 * `deleteWorld` draws on the server (`is_owner_of_world`).
 */
export function WorldFrameHeader({
  world,
  isGm,
  ownsWorld,
}: Pick<WorldFrameValue, "world" | "isGm" | "ownsWorld">) {
  const navigate = useNavigate();
  const remember = useRememberWorldChrome();
  const scene = useWorldChrome(world.id, "resumeScene", getResumeSceneName);
  const [status, setStatus] = useState<string | null>(null);
  const [isDeleting, setIsDeleting] = useState(false);

  const handleDelete = async () => {
    if (isDeleting) return;
    if (!window.confirm(`Delete '${world.name}' and its related records?`)) {
      return;
    }
    setIsDeleting(true);
    setStatus(null);
    try {
      await deleteWorld(world.id);
      remember(world.id, { world: null });
      void navigate("/worlds");
    } catch (error) {
      setStatus(
        error instanceof Error ? error.message : "Failed to delete world.",
      );
      setIsDeleting(false);
    }
  };

  return (
    <div className="grid grid-cols-[minmax(0,1fr)] gap-4">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          {/* Spec 105: the world's name leads home from every page. */}
          <h1 className="text-3xl font-semibold">
            <Link
              to={`/world/${world.id}`}
              className="rounded-sm hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-ring"
              data-testid="world-frame-home"
            >
              {world.name}
            </Link>
          </h1>
          {world.description ? (
            <p className="mt-1 line-clamp-2 max-w-[75ch] text-muted-foreground">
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
}
