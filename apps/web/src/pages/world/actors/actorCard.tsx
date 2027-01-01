import { Eye, EyeOff, Hand, UserRound } from "lucide-react";
import { Badge } from "@thunderforge/ui/badge.tsx";
import type { GalleryColumn } from "@thunderforge/ui/gallery/Gallery.tsx";
import type { ActorSummaryField, GalleryActor } from "@/api/actorsGallery";

/** "Level 6 Human Fighter", in the game system's word for the level. */
export function characterSummary(
  actor: GalleryActor,
  fields: readonly ActorSummaryField[],
): string {
  const level = fields.find((field) => field.key === "LEVEL")?.label;
  return [
    level && actor.level !== null ? `${level} ${actor.level}` : null,
    actor.race,
    actor.classes.join(" / "),
  ]
    .filter(Boolean)
    .join(" ");
}

function PlayedBy({ actor }: { actor: GalleryActor }) {
  return (
    <Badge
      variant="outline"
      className={
        actor.player ? "max-w-full" : "max-w-full border-dashed border-ring"
      }
      data-testid="actor-played-by"
    >
      <UserRound aria-hidden="true" />
      <span className="truncate">
        {actor.player ? actor.player.username : "Unassigned"}
      </span>
    </Badge>
  );
}

const NOTE =
  "inline-flex items-center gap-1 text-xs leading-5 text-muted-foreground";

/** Only a Game Master is told: a player never sees a hidden actor at all. */
function Visibility({ actor }: { actor: GalleryActor }) {
  if (actor.visibleToPlayers === null) return null;
  const Icon = actor.visibleToPlayers ? Eye : EyeOff;
  return (
    <span className={NOTE} data-testid="actor-seen">
      <Icon aria-hidden="true" className="size-3.5 shrink-0" />
      {actor.visibleToPlayers ? "Players can see this" : "Hidden from players"}
    </span>
  );
}

export function ActorFacts({
  actor,
  lacksArt,
}: {
  actor: GalleryActor;
  /** What it has no picture for, to those who could add one. */
  lacksArt: string | null;
}) {
  return (
    <>
      <Badge
        variant={actor.isNpc ? "outline" : "secondary"}
        data-testid="actor-kind"
      >
        {actor.isNpc ? "NPC" : "Player character"}
      </Badge>
      {actor.isNpc ? <Visibility actor={actor} /> : <PlayedBy actor={actor} />}
      {actor.offered ? (
        <span className={NOTE}>
          <Hand aria-hidden="true" className="size-3.5 shrink-0" />
          Players can pick this
        </span>
      ) : null}
      {lacksArt ? (
        <span className={NOTE} data-testid={`actor-lacks-art-${actor.actorId}`}>
          {lacksArt}
        </span>
      ) : null}
    </>
  );
}

const changedOn = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

/** One fact from the sheet, as text; empty when the sheet has none. */
function summaryValue(actor: GalleryActor, key: ActorSummaryField["key"]) {
  return {
    LEVEL: actor.level === null ? "" : String(actor.level),
    CLASS: actor.classes.join(" / "),
    RACE: actor.race ?? "",
    TYPE: actor.creatureType ?? "",
  }[key];
}

/** The table's columns. A fact the game system doesn't have gets none. */
export function actorColumns(
  fields: readonly ActorSummaryField[],
  isGm: boolean,
): GalleryColumn<GalleryActor>[] {
  const none = <span className="text-muted-foreground">–</span>;
  const facts = fields.map(({ key, label }): GalleryColumn<GalleryActor> => ({
    key,
    label,
    cell: (actor) => summaryValue(actor, key) || none,
    empty: (actor) => !summaryValue(actor, key),
  }));
  return [
    {
      key: "kind",
      label: "Kind",
      cell: (actor) => (actor.isNpc ? "NPC" : "Player character"),
    },
    {
      key: "player",
      label: "Player",
      cell: (actor) => (actor.isNpc ? none : <PlayedBy actor={actor} />),
      empty: (actor) => actor.isNpc,
    },
    ...facts,
    ...(isGm
      ? [
          {
            key: "visible",
            label: "Players see it",
            cell: (actor: GalleryActor) =>
              actor.isNpc ? <Visibility actor={actor} /> : none,
            empty: (actor: GalleryActor) => !actor.isNpc,
          },
        ]
      : []),
    {
      key: "changed",
      label: "Changed",
      cell: (actor) => (
        <time
          dateTime={actor.changedAt}
          className="whitespace-nowrap tabular-nums"
        >
          {changedOn.format(new Date(actor.changedAt))}
        </time>
      ),
    },
  ];
}
