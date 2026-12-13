import { useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { setLoreEntryHidden } from "@/api/lore";
import { RevealControl } from "@/pages/world/reveals/RevealControl";
import type { LoreEntryRecord } from "@/types/lore";

/**
 * Spec 105 (FR-019): the Game Master keeps an entry from players, and
 * shows it to the party or to chosen characters. Game Master only.
 */
export function LoreHiddenAndShown({
  worldId,
  entry,
  onHiddenChanged,
}: {
  worldId: string;
  entry: LoreEntryRecord;
  onHiddenChanged: (hidden: boolean) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const hidden = entry.hidden ?? false;

  const toggle = async (next: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const saved = await setLoreEntryHidden(entry.id, next);
      onHiddenChanged(saved.hidden);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="grid gap-4" data-testid="lore-hidden-and-shown">
      <Card className="grid gap-2 p-4">
        <h2 className="text-sm font-semibold tracking-wide text-muted-foreground uppercase">
          Players
        </h2>
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={hidden}
            disabled={busy}
            onChange={(event) => void toggle(event.target.checked)}
            data-testid="lore-hidden-toggle"
          />
          Hidden from players
        </label>
        <p className="text-sm text-muted-foreground">
          {hidden
            ? "A draft or a secret: players find it nowhere unless you show it to them."
            : "Every member of the world can read this entry."}
        </p>
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        ) : null}
      </Card>
      {hidden ? (
        <RevealControl
          worldId={worldId}
          target="LORE_ENTRY"
          targetId={entry.id}
          note="Shown, it opens for those players and is listed under what their character knows."
        />
      ) : null}
    </div>
  );
}
