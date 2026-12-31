import { Link } from "react-router-dom";
import type { ActorAffiliation, ActorBelonging } from "@/api/actorsGallery";

function Fact({
  worldId,
  label,
  to,
  testId,
}: {
  worldId: string;
  label: string;
  to: ActorAffiliation | null;
  testId: string;
}) {
  if (!to) return null;
  return (
    <div className="flex flex-wrap gap-x-2">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0 wrap-anywhere" data-testid={testId}>
        {to.loreEntryId ? (
          <Link
            to={`/world/${worldId}/lore/${to.loreEntryId}/view`}
            className="text-primary hover:underline"
          >
            {to.text}
          </Link>
        ) : (
          to.text
        )}
      </dd>
    </div>
  );
}

/** Spec 132 US6: where this actor is from and whom it belongs to, if known. */
export function ActorBelongingFacts({
  worldId,
  belonging,
}: {
  worldId: string;
  belonging: ActorBelonging | null;
}) {
  if (!belonging?.homeTown && !belonging?.faction) return null;
  return (
    <dl className="grid gap-1 text-sm">
      <Fact
        worldId={worldId}
        label="Home town"
        to={belonging.homeTown}
        testId="actor-home"
      />
      <Fact
        worldId={worldId}
        label="Faction"
        to={belonging.faction}
        testId="actor-faction"
      />
    </dl>
  );
}
