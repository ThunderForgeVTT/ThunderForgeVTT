import { useCallback, useEffect, useState } from "react";
import { getWorldRulesCoverage, type RulesCoverage } from "@/api/rules";
import { missingKindText } from "@/components/rules/rulesStatusText";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { Card } from "@thunderforge/ui/card/Card.tsx";

const KIND_LABEL: Record<string, string> = {
  spell: "Spells",
  monster_ability: "Monster abilities",
  item: "Items",
  condition: "Conditions",
};

function kindLabel(kind: string): string {
  return KIND_LABEL[kind] ?? `Book entries: ${kind}`;
}

/**
 * Spec 126 (R14, SC-005): how much of this world's rules content the engine
 * runs, per kind, and what is missing most. Game Masters only; loaded
 * lazily as its own route.
 */
export function RulesCoverageView({ worldId }: { worldId: string }) {
  const [coverage, setCoverage] = useState<RulesCoverage | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    getWorldRulesCoverage(worldId)
      .then((next) => {
        setError(null);
        setCoverage(next);
      })
      .catch((err: unknown) =>
        setError(
          err instanceof Error ? err.message : "Reading the coverage failed",
        ),
      );
  }, [worldId]);

  useEffect(load, [load]);

  if (error) return <p role="alert">{error}</p>;
  if (!coverage)
    return <p className="text-sm text-muted-foreground">Counting…</p>;

  return (
    <div className="grid gap-4" data-testid="rules-coverage">
      <table className="w-full text-sm">
        <thead>
          <tr className="text-left text-muted-foreground">
            <th className="py-1">Kind</th>
            <th>Runs</th>
            <th>Runs partly</th>
            <th>Needs a ruling</th>
            <th>Marked by you</th>
            <th>Total</th>
          </tr>
        </thead>
        <tbody>
          {coverage.kinds.map((k) => (
            <tr key={k.kind} data-testid={`rules-coverage-${k.kind}`}>
              <td className="py-1">{kindLabel(k.kind)}</td>
              <td data-testid="coverage-runs">{k.runs}</td>
              <td data-testid="coverage-partly">{k.partly}</td>
              <td data-testid="coverage-ruling">{k.ruling}</td>
              <td data-testid="coverage-marked">{k.markedByGm}</td>
              <td data-testid="coverage-total">{k.total}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {coverage.missing.length > 0 ? (
        <section>
          <h3 className="font-medium">What would move the most entries</h3>
          <ol
            className="list-decimal pl-5 text-sm"
            data-testid="rules-coverage-missing"
          >
            {coverage.missing.map((m) => (
              <li key={m.missingKind}>
                {missingKindText(m.missingKind)}: {m.entries}{" "}
                {m.entries === 1 ? "entry" : "entries"}
              </li>
            ))}
          </ol>
        </section>
      ) : null}
    </div>
  );
}

/** `/world/:id/rules`. */
export default function RulesCoveragePage() {
  const { world, isGm } = useWorldFrame();
  return (
    <Card className="mx-auto my-4 grid max-w-4xl gap-3 p-4">
      <h2 className="text-lg font-semibold">Rules coverage</h2>
      {isGm ? (
        <RulesCoverageView worldId={world.id} />
      ) : (
        <p>Only a Game Master sees the rules coverage.</p>
      )}
    </Card>
  );
}
