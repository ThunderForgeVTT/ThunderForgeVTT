import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { getWorldLoreEntries } from "@/api/lore";
import {
  addLoreRelationship,
  getLoreEntryRelationships,
  getWorldLoreRelationshipTypes,
  removeLoreRelationship,
  updateLoreRelationship,
  type LoreEntryRelationshipRecord,
  type LoreRelationshipTypeRecord,
} from "@/api/loreLinking";
import { useLoreChanged } from "@/pages/world/lore/useLoreChanged";

const SELECT_CLASS =
  "h-8 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50";

/** One choice in the type picker: a type read one way or the other. */
export type WordingChoice = { value: string; label: string };

/** Each type's wordings, both directions, retired ones left out. */
export function wordingChoices(
  types: LoreRelationshipTypeRecord[],
): WordingChoice[] {
  return types
    .filter((t) => !t.retired)
    .flatMap((t) => [
      { value: `${t.key}|f`, label: t.forward },
      ...(t.reverse ? [{ value: `${t.key}|r`, label: t.reverse }] : []),
    ]);
}

/** Relationships grouped by their wording as read from this entry. */
export function groupByWording(
  rels: LoreEntryRelationshipRecord[],
): [string, LoreEntryRelationshipRecord[]][] {
  const groups = new Map<string, LoreEntryRelationshipRecord[]>();
  for (const rel of rels) {
    const list = groups.get(rel.wording) ?? [];
    list.push(rel);
    groups.set(rel.wording, list);
  }
  return [...groups.entries()];
}

/**
 * Spec 113 US3 (FR-012 to FR-016): how this entry is related to others,
 * read both ways and grouped by type; editors add, annotate and remove
 * them, and whoever runs the world may keep one to themselves.
 */
export function LoreRelationshipsPanel({
  worldId,
  loreEntryId,
  canEdit,
  isGm,
}: {
  worldId: string;
  loreEntryId: string;
  canEdit: boolean;
  isGm: boolean;
}) {
  const [rels, setRels] = useState<LoreEntryRelationshipRecord[] | null>(null);
  const [types, setTypes] = useState<LoreRelationshipTypeRecord[]>([]);
  const [entries, setEntries] = useState<{ id: string; title: string }[]>([]);
  const [changed, setChanged] = useState(0);
  const [choice, setChoice] = useState("");
  const [other, setOther] = useState("");
  const [note, setNote] = useState("");
  const [gmOnly, setGmOnly] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);

  useLoreChanged(worldId, { entryId: loreEntryId, relationships: true }, () =>
    setChanged((n) => n + 1),
  );

  useEffect(() => {
    let live = true;
    getLoreEntryRelationships(loreEntryId)
      .then((found) => live && setRels(found))
      .catch(() => live && setRels([]));
    return () => {
      live = false;
    };
  }, [loreEntryId, changed]);

  useEffect(() => {
    if (!canEdit || !adding) return;
    let live = true;
    Promise.all([
      getWorldLoreRelationshipTypes(worldId),
      getWorldLoreEntries(worldId),
    ])
      .then(([foundTypes, foundEntries]) => {
        if (!live) return;
        setTypes(foundTypes);
        setEntries(
          foundEntries
            .filter((e) => e.id !== loreEntryId)
            .map((e) => ({ id: e.id, title: e.title }))
            .sort((a, b) => a.title.localeCompare(b.title)),
        );
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [worldId, loreEntryId, canEdit, adding, changed]);

  const choices = useMemo(() => wordingChoices(types), [types]);
  const groups = useMemo(() => groupByWording(rels ?? []), [rels]);

  const add = async () => {
    const [key, way] = choice.split("|");
    if (!key || !other) return;
    try {
      await addLoreRelationship({
        sourceEntryId: loreEntryId,
        targetEntryId: other,
        type: key,
        reversed: way === "r",
        note: note.trim() || null,
        gmOnly: isGm ? gmOnly : null,
      });
      setError(null);
      setNote("");
      setOther("");
      setGmOnly(false);
      setChanged((n) => n + 1);
    } catch (e) {
      setError(
        e instanceof Error ? e.message : "Could not add that relationship.",
      );
    }
  };

  if (rels === null) return null;
  if (rels.length === 0 && !canEdit) return null;
  return (
    <Card className="grid gap-3 p-4" data-testid="lore-relationships">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-semibold">Relationships</h2>
        <Link
          to={`/world/${worldId}/lore/graph`}
          className="text-sm text-primary hover:underline"
        >
          See the graph →
        </Link>
      </div>
      {groups.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          Not related to anything yet.
        </p>
      ) : (
        <dl className="grid gap-2">
          {groups.map(([wording, list]) => (
            <div key={wording} className="grid gap-1">
              <dt className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
                {wording}
              </dt>
              {list.map((rel) => (
                <dd
                  key={rel.relationship.id}
                  className="flex flex-wrap items-center gap-2 text-sm"
                  data-testid="lore-relationship"
                >
                  <Link
                    to={`/world/${worldId}/lore/${rel.other.id}/view`}
                    className="font-medium text-primary hover:underline"
                  >
                    {rel.other.title}
                  </Link>
                  {rel.relationship.note ? (
                    <span className="text-muted-foreground">
                      — {rel.relationship.note}
                    </span>
                  ) : null}
                  {rel.relationship.gmOnly ? (
                    <span className="rounded-full border px-2 text-xs">
                      Yours alone
                    </span>
                  ) : null}
                  {canEdit ? (
                    <>
                      <button
                        type="button"
                        className="text-xs text-muted-foreground underline hover:text-foreground"
                        onClick={async () => {
                          const next = window.prompt(
                            "Note",
                            rel.relationship.note ?? "",
                          );
                          if (next === null) return;
                          await updateLoreRelationship(rel.relationship.id, {
                            note: next,
                          }).catch((e: unknown) =>
                            setError(e instanceof Error ? e.message : null),
                          );
                          setChanged((n) => n + 1);
                        }}
                      >
                        Note
                      </button>
                      <button
                        type="button"
                        className="text-xs text-muted-foreground underline hover:text-foreground"
                        aria-label={`Remove ${wording} ${rel.other.title}`}
                        onClick={async () => {
                          await removeLoreRelationship(rel.relationship.id);
                          setChanged((n) => n + 1);
                        }}
                      >
                        Remove
                      </button>
                    </>
                  ) : null}
                </dd>
              ))}
            </div>
          ))}
        </dl>
      )}
      {canEdit && !adding ? (
        <Button
          variant="secondary"
          size="sm"
          className="justify-self-start"
          onClick={() => setAdding(true)}
        >
          Add a relationship
        </Button>
      ) : null}
      {canEdit && adding ? (
        <form
          className="grid gap-2 sm:grid-cols-2"
          data-testid="lore-relationship-form"
          onSubmit={(event) => {
            event.preventDefault();
            void add();
          }}
        >
          <Field label="This entry is" htmlFor="lore-relationship-type">
            <select
              id="lore-relationship-type"
              className={SELECT_CLASS}
              value={choice}
              onChange={(e) => setChoice(e.target.value)}
            >
              <option value="">Choose…</option>
              {choices.map((c) => (
                <option key={c.value} value={c.value}>
                  {c.label}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Of" htmlFor="lore-relationship-other">
            <select
              id="lore-relationship-other"
              className={SELECT_CLASS}
              value={other}
              onChange={(e) => setOther(e.target.value)}
            >
              <option value="">Choose an entry…</option>
              {entries.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.title}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Note (optional)" htmlFor="lore-relationship-note">
            <Input
              id="lore-relationship-note"
              value={note}
              maxLength={280}
              onChange={(e) => setNote(e.target.value)}
            />
          </Field>
          {isGm ? (
            <label className="flex items-center gap-2 self-end text-sm">
              <input
                type="checkbox"
                checked={gmOnly}
                onChange={(e) => setGmOnly(e.target.checked)}
              />
              Keep it to myself
            </label>
          ) : null}
          <div className="flex gap-2 sm:col-span-2">
            <Button type="submit" size="sm" disabled={!choice || !other}>
              Add
            </Button>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => setAdding(false)}
            >
              Done
            </Button>
          </div>
        </form>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </Card>
  );
}
