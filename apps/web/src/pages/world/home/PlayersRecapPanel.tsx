import { Panel } from "@thunderforge/ui/panel/Panel.tsx";
import { SessionNotesPanel } from "@/components/world/SessionNotesPanel/SessionNotesPanel";
import { updatePlayersRecap } from "@/api/worldViews";
import { LoreMarkdownRenderer } from "@/pages/world/lore/LoreMarkdownRenderer";
import type { WorldRecord } from "@/types/world";

function dateOf(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? null
    : date.toLocaleDateString(undefined, { dateStyle: "medium" });
}

/**
 * Spec 105 (FR-018): "last time", written by the Game Master for the
 * players and read by every member. Separate from the Game Master's own
 * notes, which nobody else reads.
 */
export function PlayersRecapPanel({
  world,
  isGm,
  onSaved,
}: {
  world: WorldRecord;
  isGm: boolean;
  onSaved: (patch: Partial<WorldRecord>) => void;
}) {
  const written = dateOf(world.playersRecapUpdatedAt);
  return (
    <Panel
      variant="parchment"
      className="grid gap-3 rounded-xl border border-border"
      data-testid="players-recap-panel"
    >
      <div className="grid gap-0.5">
        <h3 className="text-lg font-semibold">Last time</h3>
        <p className="text-xs text-muted-foreground">
          {isGm
            ? "What your players read about the last session. Links to anything they may not see stay plain text for them."
            : written
              ? `Written ${written}.`
              : null}
        </p>
      </div>
      {isGm ? (
        <SessionNotesPanel
          worldId={world.id}
          notes={world.playersRecap ?? null}
          isGm
          testIdPrefix="players-recap"
          emptyText="No recap yet. A few lines on what happened help everyone pick up where they left off."
          save={async (id, text) => {
            const saved = await updatePlayersRecap(id, text);
            onSaved(saved);
            return saved.playersRecap ?? "";
          }}
          onSaved={() => undefined}
        />
      ) : world.playersRecapHtml ? (
        // Rendered and sanitised by the server, per reader (lore renderer);
        // its links open inside the world.
        <div data-testid="players-recap-rendered">
          <LoreMarkdownRenderer
            html={world.playersRecapHtml}
            className="max-w-[75ch] text-sm"
          />
        </div>
      ) : (
        <p
          className="text-sm text-muted-foreground italic"
          data-testid="players-recap-empty"
        >
          No recap yet.
        </p>
      )}
    </Panel>
  );
}
