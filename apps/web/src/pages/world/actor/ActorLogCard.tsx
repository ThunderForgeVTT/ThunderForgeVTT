import { Card } from "@thunderforge/ui/card/Card.tsx";
import { ObjectiveLogList } from "@/pages/world/objectives/ObjectiveLogList";

/**
 * Spec 106 US5: on a character's page, the steps of the objectives shown to
 * them and the rewards they received.
 */
export function ActorLogCard({
  worldId,
  actorId,
}: {
  worldId: string;
  actorId: string;
}) {
  return (
    <Card className="grid gap-3 p-4" data-testid="actor-objective-log">
      <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
        Objectives and rewards
      </h2>
      <ObjectiveLogList
        worldId={worldId}
        filter={{ actorId, limit: 20 }}
        emptyText="No objectives or rewards yet."
      />
    </Card>
  );
}
