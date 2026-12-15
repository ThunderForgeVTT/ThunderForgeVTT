import { useEffect, useMemo, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { getWorldLoreKinds, setLoreEntryKind } from "@/api/lore";
import type {
  LoreEntryRecord,
  LoreInfoboxRecord,
  LoreKindRecord,
} from "@/types/lore";

/**
 * Spec 108 (US3): the facts at a glance, beside the text on a wide page
 * and above it on a narrow one. Values arrive rendered by the server,
 * links resolved for this reader and Game-Master-only rows left out for
 * players.
 */
export function LoreInfobox({ infobox }: { infobox: LoreInfoboxRecord }) {
  const rows = infobox.rows;
  if (rows.length === 0) return null;
  return (
    <aside
      className="lore-infobox grid gap-2 rounded-xl border bg-card p-4 text-sm"
      data-testid="lore-infobox"
      aria-label={infobox.kind?.name ?? "Facts"}
    >
      {infobox.kind ? (
        <p className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          {infobox.kind.name}
        </p>
      ) : null}
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1.5">
        {rows.map((row) => (
          <div
            key={row.key}
            className="contents"
            data-testid={`lore-infobox-${row.key}`}
          >
            <dt className="font-medium text-muted-foreground">
              {row.label}
              {row.gmOnly ? (
                <span className="ml-1 text-xs" title="Only you see this">
                  (yours)
                </span>
              ) : null}
            </dt>
            {/* Safe: rendered and sanitised by the server, as the entry's text is. */}
            <dd
              className="lore-markdown min-w-0 [overflow-wrap:anywhere] [&>p]:m-0"
              dangerouslySetInnerHTML={{ __html: row.html }}
            />
          </div>
        ))}
      </dl>
    </aside>
  );
}

/**
 * Spec 108 (US3): choose the entry's kind and fill in its facts. A field
 * the writer cannot see is not offered; values a kind no longer asks for
 * are listed for whoever runs the world, to keep or clear.
 */
export function LoreInfoboxEditor({
  worldId,
  entry,
  onEntryChanged,
}: {
  worldId: string;
  entry: LoreEntryRecord;
  onEntryChanged: (entry: LoreEntryRecord) => void;
}) {
  const [kinds, setKinds] = useState<LoreKindRecord[] | null>(null);
  const [kindKey, setKindKey] = useState<string>(entry.kind ?? "");
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    getWorldLoreKinds(worldId)
      .then((found) => live && setKinds(found))
      .catch(() => live && setKinds([]));
    return () => {
      live = false;
    };
  }, [worldId]);

  const saved = useMemo(() => {
    const out: Record<string, string> = {};
    for (const row of entry.infobox?.rows ?? []) out[row.key] = row.value;
    return out;
  }, [entry.infobox]);
  const retired = (entry.infobox?.rows ?? []).filter((r) => r.retired);
  const kind = kinds?.find((k) => k.key === kindKey) ?? null;
  const value = (key: string) => draft[key] ?? saved[key] ?? "";

  const save = async (values: { key: string; value: string }[]) => {
    try {
      const updated = await setLoreEntryKind({
        loreEntryId: entry.id,
        kind: kindKey || null,
        values,
      });
      onEntryChanged(updated);
      setDraft({});
      setStatus("Saved.");
    } catch (e) {
      setStatus(e instanceof Error ? e.message : "Could not save.");
    }
  };

  return (
    <Card className="grid gap-3 p-4" data-testid="lore-infobox-editor">
      <div>
        <h2 className="font-semibold">Facts at a glance</h2>
        <p className="text-sm text-muted-foreground">
          What kind of thing this is, and the facts readers see beside the text.
          Values may hold [[links]].
        </p>
      </div>
      <label className="grid gap-1 text-sm">
        <span className="font-medium">Kind</span>
        <select
          className="h-8 rounded-lg border border-input bg-transparent px-2.5 text-sm"
          value={kindKey}
          data-testid="lore-kind-select"
          onChange={(e) => {
            setKindKey(e.target.value);
            setStatus(null);
          }}
        >
          <option value="">None</option>
          {(kinds ?? []).map((k) => (
            <option key={k.key} value={k.key}>
              {k.name}
            </option>
          ))}
        </select>
      </label>
      {kind ? (
        <div className="grid gap-2">
          {kind.fields.map((field) => (
            <label key={field.key} className="grid gap-1 text-sm">
              <span className="font-medium">
                {field.label}
                {field.gmOnly ? (
                  <span className="ml-1 font-normal text-muted-foreground">
                    · only you see this
                  </span>
                ) : null}
              </span>
              <Input
                value={value(field.key)}
                data-testid={`lore-field-${field.key}`}
                maxLength={2000}
                onChange={(e) =>
                  setDraft({ ...draft, [field.key]: e.target.value })
                }
              />
            </label>
          ))}
        </div>
      ) : null}
      {retired.length > 0 ? (
        <div className="grid gap-1 text-sm" data-testid="lore-retired-values">
          <p className="font-medium">Kept from before</p>
          {retired.map((row) => (
            <div key={row.key} className="flex items-center gap-2">
              <span className="text-muted-foreground">{row.label}:</span>
              <span className="min-w-0 truncate">{row.value}</span>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void save([{ key: row.key, value: "" }])}
              >
                Clear
              </Button>
            </div>
          ))}
        </div>
      ) : null}
      <div className="flex items-center gap-3">
        <Button
          size="sm"
          data-testid="lore-infobox-save"
          onClick={() =>
            void save(
              Object.entries(draft).map(([key, v]) => ({ key, value: v })),
            )
          }
        >
          Update facts
        </Button>
        {status ? (
          <span role="status" className="text-sm text-muted-foreground">
            {status}
          </span>
        ) : null}
      </div>
    </Card>
  );
}
