import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { deleteWorld } from "@/api/world";
import { getResumeSceneName } from "@/api/worldStatistics";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { PlayPausedBanner } from "@/components/world/PlayPausedBanner";
import { WorldSessionControl } from "@/components/world/WorldSessionControl";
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

  const icon = world.images?.icon ?? null;
  const banner = world.images?.header ?? null;

  // Spec 105 (FR-031): the icon beside the name; on a header image, the
  // name sits in a scrim at the image's foot, and on a phone the banner is
  // the name strip alone.
  const title = (
    <div className="flex min-w-0 items-center gap-3">
      {icon ? (
        <img
          src={icon.thumbUrl}
          alt=""
          className="size-12 shrink-0 rounded-lg border border-border object-cover sm:size-14"
          data-testid="world-frame-icon"
        />
      ) : null}
      <div className="min-w-0">
        {/* Spec 105: the world's name leads home from every page. */}
        <h1
          className={`text-3xl font-semibold ${banner ? "text-white [text-shadow:0_1px_3px_rgb(0_0_0/0.6)]" : ""}`}
        >
          <Link
            to={`/world/${world.id}`}
            className="rounded-sm hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-ring"
            data-testid="world-frame-home"
          >
            {world.name}
          </Link>
        </h1>
        {world.description ? (
          <p
            title={world.description}
            className={`mt-1 line-clamp-2 max-w-[75ch] ${banner ? "hidden text-white/85 sm:block" : "text-muted-foreground"}`}
          >
            {world.description}
          </p>
        ) : null}
      </div>
    </div>
  );

  return (
    <div className="grid grid-cols-[minmax(0,1fr)] gap-4">
      {banner ? (
        <div
          className="relative isolate flex min-h-24 items-end overflow-hidden rounded-xl border border-border p-4 sm:min-h-44 sm:p-6"
          data-testid="world-frame-banner"
        >
          <img
            src={banner.url}
            alt=""
            className="absolute inset-0 -z-10 size-full object-cover"
            data-testid="world-frame-banner-image"
          />
          <div
            aria-hidden
            className="absolute inset-0 -z-10 bg-gradient-to-t from-black/80 via-black/35 to-black/5"
          />
          {title}
        </div>
      ) : null}
      <div
        className={`flex flex-wrap items-start gap-4 ${banner ? "justify-end" : "justify-between"}`}
      >
        {banner ? null : title}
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
          {/* Spec 123 (research D7): sessions start and end by the Game
              Master's hand. */}
          {isGm && !IN_DEMO ? <WorldSessionControl worldId={world.id} /> : null}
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
