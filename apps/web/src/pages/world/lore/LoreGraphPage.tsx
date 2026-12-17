import { useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { COMPENDIUM_OVERVIEW_SLUG } from "@/api/compendiumOverview";
import { getWorldLoreGraph, type LoreGraphRecord } from "@/api/loreLinking";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { layoutGraph } from "./loreGraphLayout";
import { useLoreChanged } from "./useLoreChanged";

const WIDTH = 1000;
const HEIGHT = 700;

export type GraphFilters = { kinds: Set<string>; types: Set<string> };

/** The graph with only the chosen kinds of entry and types of relationship. */
export function filterGraph(
  graph: LoreGraphRecord,
  { kinds, types }: GraphFilters,
): LoreGraphRecord {
  const nodes = graph.nodes.filter(
    (n) =>
      n.entry.slug !== COMPENDIUM_OVERVIEW_SLUG &&
      (kinds.size === 0 || kinds.has(n.kind ?? "")),
  );
  const ids = new Set(nodes.map((n) => n.entry.id));
  const edges = graph.edges.filter(
    (e) =>
      ids.has(e.source.id) &&
      ids.has(e.target.id) &&
      (types.size === 0 || types.has(e.type.key)),
  );
  return { ...graph, nodes, edges };
}

/** Where a node's name hangs from its dot, so it stays on the drawing. */
function labelAnchor(x: number): "start" | "middle" | "end" {
  if (x < WIDTH / 5) return "start";
  if (x > (WIDTH * 4) / 5) return "end";
  return "middle";
}

function toggle(set: Set<string>, value: string): Set<string> {
  const next = new Set(set);
  if (next.has(value)) next.delete(value);
  else next.add(value);
  return next;
}

/**
 * Spec 113 US3 (FR-017): the world's entries and how they are related, as
 * the reader may see them, filtered by kind of entry and type of
 * relationship, with the same relationships listed as text beside it.
 */
export default function LoreGraphPage() {
  const { world } = useWorldFrame();
  const worldId = world.id;
  const navigate = useNavigate();
  const [graph, setGraph] = useState<LoreGraphRecord | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [changed, setChanged] = useState(0);
  const [kinds, setKinds] = useState<Set<string>>(new Set());
  const [types, setTypes] = useState<Set<string>>(new Set());
  const [view, setView] = useState({ x: 0, y: 0, scale: 1 });
  const drag = useRef<{ x: number; y: number } | null>(null);

  useLoreChanged(worldId, "any", () => setChanged((n) => n + 1));
  useEffect(() => {
    let live = true;
    getWorldLoreGraph(worldId)
      .then((g) => live && setGraph(g))
      .catch(
        (e) => live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, [worldId, changed]);

  const shown = useMemo(
    () => (graph ? filterGraph(graph, { kinds, types }) : null),
    [graph, kinds, types],
  );
  const points = useMemo(() => {
    if (!shown) return new Map<string, { x: number; y: number }>();
    const laid = layoutGraph(
      shown.nodes.map((n) => n.entry.id),
      shown.edges.map((e) => [e.source.id, e.target.id] as const),
      { width: WIDTH, height: HEIGHT },
    );
    return new Map(laid.map((p) => [p.id, p]));
  }, [shown]);
  const kindNames = useMemo(
    () =>
      [...new Set((graph?.nodes ?? []).map((n) => n.kind ?? ""))]
        .filter(Boolean)
        .sort(),
    [graph],
  );

  if (error) {
    return (
      <p role="alert" className="p-6 text-sm text-destructive">
        The graph could not be loaded: {error}
      </p>
    );
  }
  if (!graph || !shown) return <Loader label="Loading the graph" />;
  const filtered = kinds.size > 0 || types.size > 0;

  return (
    <div
      className="mx-auto grid w-full max-w-6xl gap-6 p-4 sm:p-6"
      data-testid="lore-graph"
    >
      <header className="grid gap-1">
        <Link
          to={`/world/${worldId}/lore`}
          className="text-sm text-muted-foreground hover:text-foreground hover:underline"
        >
          ← Lore
        </Link>
        <h1 className="text-2xl font-semibold">Relationships</h1>
        <p className="text-sm text-muted-foreground">
          Who and what is tied to whom. Choose an entry to open it.
        </p>
      </header>

      <div
        className="flex flex-wrap items-center gap-2"
        data-testid="lore-graph-filters"
      >
        {kindNames.map((k) => (
          <Button
            key={`kind-${k}`}
            size="sm"
            variant={kinds.has(k) ? "primary" : "secondary"}
            aria-pressed={kinds.has(k)}
            onClick={() => setKinds((s) => toggle(s, k))}
          >
            {k}
          </Button>
        ))}
        {graph.types.map((t) => (
          <Button
            key={`type-${t.key}`}
            size="sm"
            variant={types.has(t.key) ? "primary" : "secondary"}
            aria-pressed={types.has(t.key)}
            onClick={() => setTypes((s) => toggle(s, t.key))}
          >
            {t.forward}
          </Button>
        ))}
        {filtered ? (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              setKinds(new Set());
              setTypes(new Set());
            }}
          >
            Clear all
          </Button>
        ) : null}
      </div>

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_18rem]">
        <Card className="relative min-w-0 overflow-hidden p-0">
          <div className="absolute top-2 right-2 z-10 flex gap-1">
            <Button
              size="sm"
              variant="secondary"
              aria-label="Zoom in"
              onClick={() =>
                setView((v) => ({ ...v, scale: Math.min(4, v.scale * 1.25) }))
              }
            >
              +
            </Button>
            <Button
              size="sm"
              variant="secondary"
              aria-label="Zoom out"
              onClick={() =>
                setView((v) => ({
                  ...v,
                  scale: Math.max(0.25, v.scale / 1.25),
                }))
              }
            >
              −
            </Button>
          </div>
          <svg
            viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
            className="h-[min(70vh,44rem)] w-full touch-none select-none"
            role="group"
            aria-label="Graph of lore relationships; the list beside it says the same"
            data-testid="lore-graph-canvas"
            onPointerDown={(e) => {
              drag.current = { x: e.clientX, y: e.clientY };
            }}
            onPointerMove={(e) => {
              if (!drag.current) return;
              const { x, y } = drag.current;
              drag.current = { x: e.clientX, y: e.clientY };
              setView((v) => ({
                ...v,
                x: v.x + e.clientX - x,
                y: v.y + e.clientY - y,
              }));
            }}
            onPointerUp={() => {
              drag.current = null;
            }}
            onPointerLeave={() => {
              drag.current = null;
            }}
          >
            <g
              transform={`translate(${view.x} ${view.y}) scale(${view.scale})`}
            >
              {shown.edges.map((e) => {
                const a = points.get(e.source.id);
                const b = points.get(e.target.id);
                if (!a || !b) return null;
                return (
                  <g key={e.id}>
                    <line
                      x1={a.x}
                      y1={a.y}
                      x2={b.x}
                      y2={b.y}
                      className="stroke-muted-foreground"
                      strokeWidth={1.5}
                      strokeDasharray={e.gmOnly ? "4 3" : undefined}
                    />
                    <text
                      x={(a.x + b.x) / 2}
                      y={(a.y + b.y) / 2 - 4}
                      textAnchor="middle"
                      className="fill-muted-foreground text-[11px]"
                    >
                      {e.type.forward}
                    </text>
                  </g>
                );
              })}
              {shown.nodes.map((n) => {
                const p = points.get(n.entry.id);
                if (!p) return null;
                return (
                  <g
                    key={n.entry.id}
                    role="link"
                    tabIndex={0}
                    aria-label={n.entry.title}
                    className="cursor-pointer"
                    data-testid="lore-graph-node"
                    onClick={() =>
                      void navigate(`/world/${worldId}/lore/${n.entry.id}/view`)
                    }
                    onKeyDown={(ev) => {
                      if (ev.key === "Enter")
                        void navigate(
                          `/world/${worldId}/lore/${n.entry.id}/view`,
                        );
                    }}
                  >
                    <circle cx={p.x} cy={p.y} r={7} className="fill-primary" />
                    <text
                      x={p.x}
                      y={p.y + 20}
                      // A name near an edge reads inwards, never off the
                      // drawing.
                      textAnchor={labelAnchor(p.x)}
                      className="fill-foreground text-[12px]"
                    >
                      {n.entry.title}
                    </text>
                  </g>
                );
              })}
            </g>
          </svg>
        </Card>
        <Card
          className="grid content-start gap-2 p-4"
          data-testid="lore-graph-list"
        >
          <h2 className="font-semibold">As a list</h2>
          {shown.edges.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              {filtered
                ? "No relationships of these kinds."
                : "No relationships yet. Add them from an entry's page."}
            </p>
          ) : (
            <ul className="grid gap-1 text-sm">
              {shown.edges.map((e) => (
                <li key={e.id} data-testid="lore-graph-edge">
                  <Link
                    to={`/world/${worldId}/lore/${e.source.id}/view`}
                    className="text-primary hover:underline"
                  >
                    {e.source.title}
                  </Link>{" "}
                  <span className="text-muted-foreground">
                    {e.type.forward}
                  </span>{" "}
                  <Link
                    to={`/world/${worldId}/lore/${e.target.id}/view`}
                    className="text-primary hover:underline"
                  >
                    {e.target.title}
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>
    </div>
  );
}
