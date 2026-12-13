import { Link } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import type { Backlink, LinkKind } from "@/api/backlinks";
import { useBacklinks } from "@/hooks/useBacklinks";

const GROUPS: { kind: LinkKind; label: string }[] = [
  { kind: "LORE_ENTRY", label: "Lore" },
  { kind: "ACTOR", label: "Characters" },
  { kind: "ITEM", label: "Items" },
  { kind: "SCENE", label: "Scenes" },
  { kind: "OBJECTIVE", label: "Objectives" },
  { kind: "ABILITY", label: "Abilities" },
];

export interface LinkedFromPanelProps {
  worldId: string;
  kind: LinkKind;
  id: string;
  /** Kept for the specs that look for each page's former card. */
  testId?: string;
  /** Sources shown elsewhere on the page already. */
  exclude?: LinkKind[];
  emptyText?: string;
}

/**
 * Spec 105 US5 (FR-022): everything that links here, from any kind of
 * text, grouped by kind. Only what the reader may see is listed, title and
 * all (the server decides).
 */
export function LinkedFromPanel({
  worldId,
  kind,
  id,
  testId,
  exclude = [],
  emptyText = "Nothing links here yet.",
}: LinkedFromPanelProps) {
  const { backlinks, loading } = useBacklinks(worldId, kind, id);
  const shown = backlinks.filter((b) => !exclude.includes(b.kind));
  const groups = GROUPS.map((g) => ({
    ...g,
    items: shown.filter((b) => b.kind === g.kind),
  })).filter((g) => g.items.length > 0);

  return (
    <Card className="grid gap-3 p-4" data-testid={testId}>
      <div className="grid gap-3" data-testid="linked-from">
        <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
          Linked from
        </h2>
        {loading ? null : groups.length === 0 ? (
          <p
            className="text-sm text-muted-foreground italic"
            data-testid="linked-from-empty"
          >
            {emptyText}
          </p>
        ) : (
          groups.map((group) => (
            <section key={group.kind} className="grid gap-1">
              <h3 className="text-xs text-muted-foreground">{group.label}</h3>
              <ul className="grid gap-1">
                {group.items.map((source: Backlink) => (
                  <li key={`${source.kind}:${source.id}`}>
                    <Link
                      to={source.href}
                      className="text-sm text-primary hover:underline"
                      data-testid={`linked-from-${source.id}`}
                    >
                      {source.title}
                    </Link>
                  </li>
                ))}
              </ul>
            </section>
          ))
        )}
      </div>
    </Card>
  );
}
