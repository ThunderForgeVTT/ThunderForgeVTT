import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { getActorInventory } from "@/api/inventory";
import type { WorldActorRecord } from "@/types/actor";
import type { InventoryEntryRecord } from "@/types/inventory";

/** Spec 105 (FR-016): what the player's character holds, each item a link. */
export function PlayerCarrySection({
  worldId,
  focus,
}: {
  worldId: string;
  focus: WorldActorRecord | null;
}) {
  const [entries, setEntries] = useState<InventoryEntryRecord[] | null>(null);
  const focusId = focus?.id ?? null;
  useEffect(() => {
    if (!focusId) return;
    let active = true;
    getActorInventory(focusId)
      .then((rows) => active && setEntries(rows))
      .catch(() => active && setEntries([]));
    return () => {
      active = false;
    };
  }, [focusId]);

  if (!focus) {
    return (
      <p
        className="text-sm text-muted-foreground"
        data-testid="player-carry-none"
      >
        Choose a character to see what they carry.
      </p>
    );
  }
  if (entries === null) {
    return (
      <p className="text-sm text-muted-foreground">Looking in the pack…</p>
    );
  }
  if (entries.length === 0) {
    return (
      <p
        className="text-sm text-muted-foreground"
        data-testid="player-carry-empty"
      >
        {focus.label} carries nothing yet.
      </p>
    );
  }
  return (
    <Card className="p-2" data-testid="player-carry">
      <ul className="divide-y divide-border">
        {entries.map((entry) => (
          <li
            key={entry.id}
            className="flex items-center justify-between gap-3 px-3 py-2"
          >
            <Link
              to={`/world/${worldId}/item/${entry.itemId}/view`}
              className="min-w-0 truncate underline-offset-2 hover:underline"
              data-testid={`player-carry-item-${entry.itemId}`}
            >
              {entry.itemName}
            </Link>
            <span className="text-sm text-muted-foreground tabular-nums">
              ×{entry.quantity}
            </span>
          </li>
        ))}
      </ul>
    </Card>
  );
}
