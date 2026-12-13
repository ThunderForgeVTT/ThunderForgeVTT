import { useEffect, useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import {
  describeMovement,
  getItemReceipts,
  type InventoryMovementRecord,
} from "@/api/tracing";

/**
 * Spec 106 US6 (FR-032): on an item's page, who received it and how,
 * among the characters the reader may see.
 */
export function ItemReceipts({ itemId }: { itemId: string }) {
  const [rows, setRows] = useState<InventoryMovementRecord[] | null>(null);

  useEffect(() => {
    let active = true;
    getItemReceipts(itemId)
      .then((r) => active && setRows(r))
      .catch(() => active && setRows([]));
    return () => {
      active = false;
    };
  }, [itemId]);

  if (rows === null || rows.length === 0) return null;
  return (
    <Card className="grid gap-2 p-4" data-testid="item-receipts">
      <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
        Who received it
      </h2>
      <ul className="grid gap-1 text-sm">
        {rows.map((m) => (
          <li key={m.id} data-testid={`item-receipt-${m.actorId}`}>
            {m.actorLabel}: {m.quantity} — {describeMovement(m)}
          </li>
        ))}
      </ul>
    </Card>
  );
}
