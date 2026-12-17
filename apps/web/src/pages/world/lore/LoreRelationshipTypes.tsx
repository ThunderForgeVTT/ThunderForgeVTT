import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import {
  createLoreRelationshipType,
  deleteLoreRelationshipType,
  getWorldLoreRelationshipTypes,
  moveLoreRelationships,
  retireLoreRelationshipType,
  updateLoreRelationshipType,
  type LoreRelationshipTypeRecord,
} from "@/api/loreLinking";

const SELECT_CLASS =
  "h-8 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50";

/** How a type reads: "member of / has member", or one wording both ways. */
export function describeType(t: LoreRelationshipTypeRecord): string {
  return t.reverse ? `${t.forward} / ${t.reverse}` : `${t.forward} (both ways)`;
}

/**
 * Spec 113 (FR-035 to FR-039): the world's own relationship types, beside
 * the built-in ones, modelled on the kinds editor: add, rename, retire or
 * restore, move a type's relationships to another, and delete unused ones.
 */
export function LoreRelationshipTypes({ worldId }: { worldId: string }) {
  const [types, setTypes] = useState<LoreRelationshipTypeRecord[] | null>(null);
  const [forward, setForward] = useState("");
  const [reverse, setReverse] = useState("");
  const [bothWays, setBothWays] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  const load = () =>
    getWorldLoreRelationshipTypes(worldId, true)
      .then(setTypes)
      .catch(() => setTypes([]));
  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [worldId]);

  const run = async (work: () => Promise<unknown>) => {
    setError(null);
    setNote(null);
    try {
      await work();
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const own = (types ?? []).filter((t) => !t.builtIn);
  const builtIn = (types ?? []).filter((t) => t.builtIn);
  const targets = (types ?? []).filter((t) => !t.retired);

  return (
    <details
      className="rounded-xl border p-4"
      data-testid="lore-relationship-types"
    >
      <summary className="cursor-pointer font-semibold">
        Your kinds of relationship
      </summary>
      <p className="mt-1 text-sm text-muted-foreground">
        {builtIn.map((t) => t.forward).join(", ")} come with every world. Add
        your own, with how each reads from either end.
      </p>
      <ul className="mt-3 grid gap-2">
        {own.map((t) => (
          <li
            key={t.key}
            className="flex flex-wrap items-center gap-2 text-sm"
            data-testid="lore-relationship-type"
          >
            <span
              className={t.retired ? "text-muted-foreground line-through" : ""}
            >
              {describeType(t)}
            </span>
            {t.retired ? (
              <span className="rounded-full border px-2 text-xs">Retired</span>
            ) : null}
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                const next = window.prompt(
                  "Reads from the first entry",
                  t.forward,
                );
                if (!next) return;
                const back = t.bothWays
                  ? undefined
                  : (window.prompt(
                      "Reads from the second entry",
                      t.reverse ?? "",
                    ) ?? undefined);
                void run(() =>
                  updateLoreRelationshipType({
                    typeId: t.key,
                    forward: next,
                    reverse: back,
                  }),
                );
              }}
            >
              Rename
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() =>
                void run(() => retireLoreRelationshipType(t.key, !t.retired))
              }
            >
              {t.retired ? "Restore" : "Retire"}
            </Button>
            <select
              aria-label={`Move ${t.forward} relationships to`}
              className={SELECT_CLASS}
              value=""
              onChange={(e) => {
                const to = e.target.value;
                if (!to) return;
                void run(async () => {
                  const left = await moveLoreRelationships(t.key, to);
                  if (left.length > 0) {
                    setNote(
                      `${left.length} left as "${t.forward}": the other type already joins those entries.`,
                    );
                  }
                });
              }}
            >
              <option value="">Move to…</option>
              {targets
                .filter((x) => x.key !== t.key)
                .map((x) => (
                  <option key={x.key} value={x.key}>
                    {x.forward}
                  </option>
                ))}
            </select>
            <Button
              size="sm"
              variant="ghost"
              aria-label={`Delete ${t.forward}`}
              onClick={() => void run(() => deleteLoreRelationshipType(t.key))}
            >
              Delete
            </Button>
          </li>
        ))}
      </ul>
      <form
        className="mt-3 grid gap-2 sm:grid-cols-[1fr_1fr_auto_auto] sm:items-center"
        onSubmit={(event) => {
          event.preventDefault();
          void run(async () => {
            await createLoreRelationshipType({
              worldId,
              forward,
              reverse: bothWays ? null : reverse,
              bothWays,
            });
            setForward("");
            setReverse("");
            setBothWays(false);
          });
        }}
      >
        <Input
          value={forward}
          onChange={(e) => setForward(e.target.value)}
          placeholder="sworn to"
          aria-label="How it reads from the first entry"
          maxLength={60}
        />
        <Input
          value={reverse}
          onChange={(e) => setReverse(e.target.value)}
          placeholder="holds the oath of"
          aria-label="How it reads from the second entry"
          maxLength={60}
          disabled={bothWays}
        />
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={bothWays}
            onChange={(e) => setBothWays(e.target.checked)}
          />
          Reads the same both ways
        </label>
        <Button
          type="submit"
          variant="secondary"
          disabled={!forward.trim() || (!bothWays && !reverse.trim())}
        >
          Add
        </Button>
      </form>
      {note ? (
        <p role="status" className="mt-2 text-sm">
          {note}
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="mt-2 text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </details>
  );
}
