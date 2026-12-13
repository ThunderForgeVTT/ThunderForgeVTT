import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { getWorldActors } from "@/api/actors";
import { grantReward } from "@/api/rewards";
import type { WorldActorRecord } from "@/types/actor";
import type { ObjectiveRecord } from "@/types/objectives";
import {
  describeReward,
  splitReward,
  type GrantRewardInput,
  type PlannedRewardRecord,
  type RewardShare,
} from "@/types/rewards";

/** The characters a grant defaults to (FR-019): those the objective is
 * shown to, or every player character when it is shown to the party. */
export function defaultRecipients(
  objective: ObjectiveRecord,
  characters: WorldActorRecord[],
): string[] {
  if (objective.shownTo.some((r) => r.toActorId === null)) {
    return characters.map((c) => c.id);
  }
  const shown = new Set(objective.shownTo.map((r) => r.toActorId));
  return characters.filter((c) => shown.has(c.id)).map((c) => c.id);
}

/**
 * Spec 106 (FR-019, FR-020): who receives a reward, each or shared, with
 * the split shown before the Game Master confirms. The server decides and
 * applies; this only asks.
 */
export function GrantDialog({
  worldId,
  objective,
  reward,
  onDone,
  onCancel,
}: {
  worldId: string;
  objective: ObjectiveRecord;
  /** The planned reward, with everything but who and how. */
  reward: PlannedRewardRecord;
  onDone: () => void;
  onCancel: () => void;
}) {
  const [characters, setCharacters] = useState<WorldActorRecord[]>([]);
  const [chosen, setChosen] = useState<string[]>([]);
  const [share, setShare] = useState<RewardShare>("EACH");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    getWorldActors(worldId)
      .then((rows) => {
        if (!active) return;
        const pcs = rows.filter((a) => !a.isNpc);
        setCharacters(pcs);
        setChosen(defaultRecipients(objective, pcs));
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [worldId, objective]);

  const counted =
    reward.kind === "ITEM" ||
    reward.kind === "CURRENCY" ||
    reward.kind === "ADVANCEMENT";
  const ordered = characters.filter((c) => chosen.includes(c.id));
  const split = counted
    ? splitReward(reward.amount ?? 0, ordered.length, share)
    : [];

  const confirm = async () => {
    setBusy(true);
    setError(null);
    const input: GrantRewardInput = {
      worldId,
      plannedRewardId: reward.id,
      actorIds: ordered.map((c) => c.id),
      share,
    };
    try {
      await grantReward(input);
      onDone();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-label={`Grant ${describeReward(reward)}`}
      className="grid gap-3 rounded-xl border border-border p-3"
      data-testid="grant-dialog"
    >
      <p className="font-medium">Grant {describeReward(reward)}</p>
      <fieldset className="grid gap-1">
        <legend className="text-sm">Who receives it</legend>
        {characters.map((actor) => (
          <label key={actor.id} className="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={chosen.includes(actor.id)}
              onChange={(event) =>
                setChosen((ids) =>
                  event.target.checked
                    ? [...ids, actor.id]
                    : ids.filter((id) => id !== actor.id),
                )
              }
              data-testid={`grant-pick-${actor.id}`}
            />
            {actor.label}
          </label>
        ))}
      </fieldset>
      {counted && ordered.length > 1 ? (
        <fieldset className="flex flex-wrap gap-4 text-sm">
          <legend className="sr-only">How it is shared</legend>
          <label className="flex items-center gap-2">
            <input
              type="radio"
              name="grant-share"
              checked={share === "EACH"}
              onChange={() => setShare("EACH")}
              data-testid="grant-share-each"
            />
            Each receives it
          </label>
          <label className="flex items-center gap-2">
            <input
              type="radio"
              name="grant-share"
              checked={share === "SHARED"}
              onChange={() => setShare("SHARED")}
              data-testid="grant-share-shared"
            />
            Shared among them
          </label>
        </fieldset>
      ) : null}
      {counted && ordered.length > 0 ? (
        <ul className="grid gap-0.5 text-sm" data-testid="grant-split">
          {ordered.map((c, i) => (
            <li key={c.id}>
              {c.label}: {split[i]}
            </li>
          ))}
        </ul>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <div className="flex gap-2">
        <Button
          disabled={busy || ordered.length === 0}
          onClick={() => void confirm()}
          data-testid="grant-confirm"
        >
          Grant
        </Button>
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
