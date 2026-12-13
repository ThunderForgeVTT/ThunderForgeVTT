import { useState } from "react";
import { Link } from "react-router-dom";
import {
  describeMovement,
  getInventoryOrigins,
  type InventoryMovementRecord,
} from "@/api/tracing";

/**
 * Spec 106 US6 (FR-031): "Where from?" on an inventory row. Asks the
 * server once, on the first click, and shows each arrival of this item;
 * none means it arrived before tracing began.
 */
export function InventoryOrigin({
  worldId,
  actorId,
  itemId,
}: {
  worldId: string;
  actorId: string;
  itemId: string | null;
}) {
  const [rows, setRows] = useState<InventoryMovementRecord[] | null>(null);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggle = () => {
    setOpen((o) => !o);
    if (rows !== null) return;
    getInventoryOrigins(actorId)
      .then((all) =>
        setRows(all.filter((m) => m.itemId === itemId && m.quantity > 0)),
      )
      .catch((err: unknown) =>
        setError(err instanceof Error ? err.message : String(err)),
      );
  };

  return (
    <div className="text-xs">
      <button
        type="button"
        className="text-muted-foreground underline underline-offset-2"
        aria-expanded={open}
        onClick={toggle}
        data-testid="inventory-where-from"
      >
        Where from?
      </button>
      {open ? (
        error ? (
          <p role="alert" className="text-destructive">
            {error}
          </p>
        ) : rows === null ? null : rows.length === 0 ? (
          <p data-testid="inventory-origin-untraced">
            Received before tracing began.
          </p>
        ) : (
          <ul data-testid="inventory-origin">
            {rows.map((m) => (
              <li key={m.id}>
                {m.quantity} —{" "}
                {m.grant?.objectiveId ? (
                  <Link
                    to={`/world/${worldId}/objectives/${m.grant.objectiveId}`}
                  >
                    {describeMovement(m)}
                  </Link>
                ) : (
                  describeMovement(m)
                )}
                , {new Date(m.createdAt).toLocaleDateString()}
              </li>
            ))}
          </ul>
        )
      ) : null}
    </div>
  );
}
