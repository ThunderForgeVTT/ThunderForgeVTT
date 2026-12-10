import { Link } from "react-router-dom";
import {
  interfacePackLabel,
  useInterfacePacks,
} from "@/appearance/interface-pack-label";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { FantasyIcon } from "@thunderforge/ui/fantasy-icon/FantasyIcon.tsx";
import { useWorldPlayState } from "@/hooks/useWorldPlayState";
import { formatPauseMoment, pausedSince } from "@/pages/world/playPauseStatus";
import type { WorldRecord } from "@/types/world";

interface WorldCardProps {
  world: WorldRecord;
  showOwner?: boolean;
}

function formatTimestamp(value: string) {
  return new Date(value).toLocaleDateString();
}

function shortenId(value: string) {
  return `${value.slice(0, 8)}...`;
}

export function WorldCard({ world, showOwner = false }: WorldCardProps) {
  const packs = useInterfacePacks();
  // Spec 051 US5: that and when, never why. Refused (and so absent) for an
  // operator browsing worlds they are not a member of.
  const pausedAt = pausedSince(useWorldPlayState(world.id));

  return (
    <Card surface="parchment" className="grid gap-4 p-5">
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-3">
          <span className="inline-grid size-9 shrink-0 place-items-center rounded-full border border-border bg-secondary">
            <FantasyIcon name="worlds" size={16} />
          </span>
          <div>
            <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
              World
            </p>
            <h2 className="text-lg font-semibold">{world.name}</h2>
          </div>
        </div>
        <span className="text-xs text-muted-foreground">
          Updated {formatTimestamp(world.updatedAt)}
        </span>
      </div>

      {pausedAt ? (
        <p
          data-testid="world-card-play-paused"
          className="rounded-md border border-border bg-muted px-3 py-2 text-sm font-medium text-foreground"
        >
          Play paused by an operator since{" "}
          <time dateTime={pausedAt} className="tabular-nums">
            {formatPauseMoment(pausedAt, "short")}
          </time>
        </p>
      ) : null}

      <p className="text-sm text-muted-foreground">
        {world.description ??
          "This world has been created, but its deeper lore will be written in a later phase."}
      </p>

      <div className="grid grid-cols-2 gap-3 text-sm">
        <div>
          <span className="block text-xs text-muted-foreground">
            Game system
          </span>
          <strong className="font-medium">
            {world.gameSystemId ?? "Unbound placeholder"}
          </strong>
        </div>
        <div>
          <span className="block text-xs text-muted-foreground">
            Interface pack
          </span>
          <strong className="font-medium">
            {interfacePackLabel(world.interfacePackId, packs)}
          </strong>
        </div>
        <div>
          <span className="block text-xs text-muted-foreground">Created</span>
          <strong className="font-medium">
            {formatTimestamp(world.createdAt)}
          </strong>
        </div>
        {showOwner ? (
          <div>
            <span className="block text-xs text-muted-foreground">Owner</span>
            <strong className="font-medium">
              {shortenId(world.createdBy)}
            </strong>
          </div>
        ) : null}
      </div>

      <div className="flex flex-wrap gap-2">
        <Button asChild icon="worlds">
          <Link to={`/world/${world.id}`}>Open dashboard</Link>
        </Button>
        <Button asChild variant="ghost" icon="spark">
          <Link to={`/world/${world.id}`}>Enter world</Link>
        </Button>
      </div>
    </Card>
  );
}
