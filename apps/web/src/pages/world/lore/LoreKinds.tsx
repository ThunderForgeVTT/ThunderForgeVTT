import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import {
  createLoreKind,
  deleteLoreKind,
  getLoreKindIndex,
  getWorldLoreKinds,
  updateLoreKind,
} from "@/api/lore";
import type {
  LoreEntryRecord,
  LoreKindFieldRecord,
  LoreKindRecord,
} from "@/types/lore";
import { useResetOnChange } from "@/hooks/useResetOnChange";

type IndexRow = Pick<LoreEntryRecord, "id" | "title" | "kind" | "infobox">;

/**
 * Spec 108 (FR-024): every entry of one kind, with its facts in columns,
 * narrowed by a field's value. Only what the reader may see: the server
 * lists the entries and rows they may.
 */
export function LoreKindIndex({ worldId }: { worldId: string }) {
  const [kinds, setKinds] = useState<LoreKindRecord[]>([]);
  const [rows, setRows] = useState<IndexRow[] | null>(null);
  const [kindKey, setKindKey] = useState("");
  const [fieldKey, setFieldKey] = useState("");
  const [needle, setNeedle] = useState("");
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (!open) return;
    let live = true;
    Promise.all([getWorldLoreKinds(worldId), getLoreKindIndex(worldId)])
      .then(([k, r]) => {
        if (!live) return;
        setKinds(k);
        setRows(r);
      })
      .catch(() => live && setRows([]));
    return () => {
      live = false;
    };
  }, [worldId, open]);

  const used = useMemo(
    () => kinds.filter((k) => (rows ?? []).some((r) => r.kind === k.key)),
    [kinds, rows],
  );
  const kind = used.find((k) => k.key === kindKey) ?? used[0] ?? null;
  const shown = useMemo(() => {
    if (!kind) return [];
    const wanted = needle.trim().toLowerCase();
    return (rows ?? [])
      .filter((r) => r.kind === kind.key)
      .filter((r) => {
        if (!wanted || !fieldKey) return true;
        const value = r.infobox?.rows.find((x) => x.key === fieldKey)?.value;
        return value?.toLowerCase().includes(wanted) ?? false;
      })
      .sort((a, b) => a.title.localeCompare(b.title));
  }, [rows, kind, fieldKey, needle]);

  return (
    <details
      className="rounded-xl border p-4"
      data-testid="lore-kind-index"
      onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}
    >
      <summary className="cursor-pointer font-semibold">By kind</summary>
      {rows === null ? null : used.length === 0 ? (
        <p className="mt-2 text-sm text-muted-foreground">
          No entry has a kind yet. Give one a kind on its edit page.
        </p>
      ) : (
        <div className="mt-3 grid gap-3">
          <div className="flex flex-wrap gap-2">
            {used.map((k) => (
              <Button
                key={k.key}
                size="sm"
                variant={k.key === kind?.key ? "primary" : "ghost"}
                aria-pressed={k.key === kind?.key}
                onClick={() => {
                  setKindKey(k.key);
                  setFieldKey("");
                  setNeedle("");
                }}
              >
                {k.name}
              </Button>
            ))}
          </div>
          {kind && kind.fields.length > 0 ? (
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <select
                aria-label="Field to filter by"
                className="h-8 rounded-lg border border-input bg-transparent px-2"
                value={fieldKey}
                data-testid="lore-kind-filter-field"
                onChange={(e) => setFieldKey(e.target.value)}
              >
                <option value="">Any field</option>
                {kind.fields.map((f) => (
                  <option key={f.key} value={f.key}>
                    {f.label}
                  </option>
                ))}
              </select>
              <Input
                className="max-w-56"
                value={needle}
                disabled={!fieldKey}
                placeholder="contains…"
                aria-label="Value contains"
                data-testid="lore-kind-filter-value"
                onChange={(e) => setNeedle(e.target.value)}
              />
            </div>
          ) : null}
          {kind ? (
            <div className="overflow-x-auto">
              <table className="w-full text-left text-sm">
                <thead>
                  <tr className="border-b">
                    <th className="py-1 pr-3 font-medium">Entry</th>
                    {kind.fields.map((f) => (
                      <th key={f.key} className="py-1 pr-3 font-medium">
                        {f.label}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {shown.map((r) => (
                    <tr key={r.id} className="border-b last:border-0">
                      <td className="py-1 pr-3">
                        <Link
                          to={`/world/${worldId}/lore/${r.id}/view`}
                          className="text-primary hover:underline"
                        >
                          {r.title}
                        </Link>
                      </td>
                      {kind.fields.map((f) => (
                        <td key={f.key} className="py-1 pr-3">
                          {r.infobox?.rows.find((x) => x.key === f.key)
                            ?.value ?? ""}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}
        </div>
      )}
    </details>
  );
}

/** Spec 108 (FR-021): the world's own kinds, for whoever runs it. */
export function LoreKindsEditor({ worldId }: { worldId: string }) {
  const [kinds, setKinds] = useState<LoreKindRecord[] | null>(null);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const load = () =>
    getWorldLoreKinds(worldId)
      .then((k) => setKinds(k.filter((x) => !x.builtIn)))
      .catch(() => setKinds([]));
  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [worldId]);

  const run = async (work: () => Promise<unknown>) => {
    setError(null);
    try {
      await work();
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <details className="rounded-xl border p-4" data-testid="lore-kinds-editor">
      <summary className="cursor-pointer font-semibold">
        Your kinds of lore
      </summary>
      <p className="mt-1 text-sm text-muted-foreground">
        Location, Person, Faction, Item and Event come with every world. Add
        your own, with the facts each asks for.
      </p>
      <div className="mt-3 grid gap-3">
        {(kinds ?? []).map((kind) => (
          <KindCard
            key={kind.key}
            kind={kind}
            onSave={(fields) => run(() => updateLoreKind(kind.key, { fields }))}
            onRename={(n) => run(() => updateLoreKind(kind.key, { name: n }))}
            onDelete={() => run(() => deleteLoreKind(kind.key))}
          />
        ))}
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            const n = name.trim();
            if (!n) return;
            void run(() => createLoreKind(worldId, n, [])).then(() =>
              setName(""),
            );
          }}
        >
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="A new kind, e.g. Ship"
            aria-label="New kind's name"
            data-testid="lore-kind-name"
            maxLength={60}
          />
          <Button type="submit" variant="secondary" disabled={!name.trim()}>
            Add kind
          </Button>
        </form>
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        ) : null}
      </div>
    </details>
  );
}

function KindCard({
  kind,
  onSave,
  onRename,
  onDelete,
}: {
  kind: LoreKindRecord;
  onSave: (fields: LoreKindFieldRecord[]) => Promise<void>;
  onRename: (name: string) => Promise<void>;
  onDelete: () => Promise<void>;
}) {
  const [fields, setFields] = useState(kind.fields);
  const [label, setLabel] = useState("");
  // A saved kind comes back with new fields; show those, not the draft.
  useResetOnChange(kind.fields, () => setFields(kind.fields));
  return (
    <Card className="grid gap-2 p-3" data-testid={`lore-kind-${kind.name}`}>
      <div className="flex items-center gap-2">
        <Input
          defaultValue={kind.name}
          aria-label="Kind's name"
          onBlur={(e) => {
            const n = e.target.value.trim();
            if (n && n !== kind.name) void onRename(n);
          }}
        />
        <Button size="sm" variant="danger" onClick={() => void onDelete()}>
          Delete
        </Button>
      </div>
      <ul className="grid gap-1 text-sm">
        {fields.map((f, i) => (
          <li key={f.key || i} className="flex items-center gap-2">
            <span className="min-w-0 flex-1 truncate">{f.label}</span>
            <label className="flex items-center gap-1 text-muted-foreground">
              <input
                type="checkbox"
                checked={f.gmOnly}
                onChange={(e) => {
                  const next = fields.map((x, j) =>
                    j === i ? { ...x, gmOnly: e.target.checked } : x,
                  );
                  setFields(next);
                  void onSave(next);
                }}
              />
              Only me
            </label>
            <button
              type="button"
              aria-label={`Remove ${f.label}`}
              className="text-muted-foreground hover:text-foreground"
              onClick={() => {
                const next = fields.filter((_, j) => j !== i);
                setFields(next);
                void onSave(next);
              }}
            >
              ×
            </button>
          </li>
        ))}
      </ul>
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          const l = label.trim();
          if (!l) return;
          const next = [...fields, { key: "", label: l, gmOnly: false }];
          setLabel("");
          void onSave(next);
        }}
      >
        <Input
          value={label}
          onChange={(e) => setLabel(e.target.value)}
          placeholder="A fact it asks for"
          aria-label={`New field for ${kind.name}`}
          data-testid="lore-kind-field-label"
          maxLength={60}
        />
        <Button
          type="submit"
          size="sm"
          variant="secondary"
          disabled={!label.trim()}
        >
          Add field
        </Button>
      </form>
    </Card>
  );
}
