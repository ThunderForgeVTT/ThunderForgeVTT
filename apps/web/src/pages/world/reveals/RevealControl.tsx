import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { getWorldActors } from "@/api/actors";
import { getShownTo, reveal, withdrawReveal } from "@/api/reveals";
import type { WorldActorRecord } from "@/types/actor";
import type { RevealRecord, RevealTarget } from "@/types/reveals";

/**
 * Spec 105 (FR-019, FR-020): the Game Master shows an NPC or a lore entry
 * to the party in one click, or to chosen characters as a secret, and sees
 * and withdraws what was shown. Game Master only; mount it only for them.
 */
export function RevealControl({
  worldId,
  target,
  targetId,
  note,
  onChanged,
}: {
  worldId: string;
  target: RevealTarget;
  targetId: string;
  /** Why showing matters for this thing, under the heading. */
  note?: string;
  onChanged?: () => void;
}) {
  const [reveals, setReveals] = useState<RevealRecord[] | null>(null);
  const [characters, setCharacters] = useState<WorldActorRecord[]>([]);
  const [picking, setPicking] = useState(false);
  const [chosen, setChosen] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    getShownTo(target, worldId, targetId)
      .then(setReveals)
      .catch(() => setReveals([]));
  }, [target, worldId, targetId]);

  useEffect(load, [load]);
  useEffect(() => {
    let active = true;
    getWorldActors(worldId)
      .then((rows) => active && setCharacters(rows.filter((a) => !a.isNpc)))
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [worldId]);

  const run = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
      load();
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const toParty = reveals?.some((r) => r.toActorId === null) ?? false;

  return (
    <Card className="grid gap-3 p-4" data-testid="reveal-control">
      <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
        Shown to
      </h2>
      {note ? <p className="text-sm text-muted-foreground">{note}</p> : null}
      {reveals && reveals.length > 0 ? (
        <ul className="flex flex-wrap gap-2" data-testid="reveal-chips">
          {reveals.map((r) => (
            <li
              key={r.id}
              className="flex items-center gap-1 rounded-full border border-border bg-muted/40 py-0.5 pr-1 pl-3 text-sm"
              data-testid={`reveal-chip-${r.toActorId ?? "party"}`}
            >
              {r.toActorId
                ? `${r.toActorLabel ?? "A character"} only`
                : "The party"}
              <button
                type="button"
                className="rounded-full px-1.5 text-muted-foreground hover:bg-muted hover:text-foreground"
                aria-label={`Withdraw from ${r.toActorLabel ?? "the party"}`}
                disabled={busy}
                onClick={() => void run(() => withdrawReveal(r.id))}
                data-testid={`reveal-withdraw-${r.toActorId ?? "party"}`}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-sm text-muted-foreground italic">
          No one has been shown this.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="secondary"
          disabled={busy || toParty}
          onClick={() => void run(() => reveal(worldId, target, targetId))}
          data-testid="reveal-party"
        >
          Show the party
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={busy || characters.length === 0}
          aria-expanded={picking}
          onClick={() => setPicking((open) => !open)}
          data-testid="reveal-some"
        >
          Show only…
        </Button>
      </div>
      {picking ? (
        <fieldset className="grid gap-2" data-testid="reveal-picker">
          <legend className="text-sm">Characters who learn this</legend>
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
                data-testid={`reveal-pick-${actor.id}`}
              />
              {actor.label}
            </label>
          ))}
          <Button
            size="sm"
            variant="secondary"
            className="justify-self-start"
            disabled={busy || chosen.length === 0}
            onClick={() =>
              void run(async () => {
                await reveal(worldId, target, targetId, chosen);
                setChosen([]);
                setPicking(false);
              })
            }
            data-testid="reveal-some-confirm"
          >
            Show them
          </Button>
        </fieldset>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </Card>
  );
}
