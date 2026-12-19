/**
 * Spec 120 FR-014 to FR-016: edit mode's Sheet panel. Upload sheet starts
 * spec 048's import for this character; the D&D Beyond link and Resync are
 * spec 118's. Both were beside the Edit button in view mode; they belong to
 * changing the character, so they live here now.
 *
 * Drawn only where an import can work: the sheet-import switch is on and the
 * character's system reads sheets. The buttons inside check again, and the
 * server refuses regardless.
 */
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import {
  BringInSheetButton,
  useSystemReadsSheets,
} from "@/pages/world/actor/import/BringInSheetButton";
import { DndBeyondActorLink } from "@/pages/world/actor/import/DndBeyondActorLink";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import type { WorldActorRecord } from "@/types/actor";

export function SheetSourcePanel({
  worldId,
  actor,
}: {
  worldId: string;
  actor: WorldActorRecord;
}) {
  const flagOn = useFeatureFlag("feature.sheet_import");
  const reads = useSystemReadsSheets(flagOn ? actor.gameSystemId : null);
  if (!flagOn || !reads) return null;
  return (
    <Card
      className="grid min-w-0 gap-4 p-4"
      role="region"
      aria-labelledby="actor-sheet-panel-title"
      data-testid="actor-sheet-panel"
    >
      <div className="grid gap-1">
        <h2 id="actor-sheet-panel-title" className="text-base font-semibold">
          Sheet
        </h2>
        <p className="text-sm text-muted-foreground">
          Upload the character&apos;s latest sheet as they grow. You review
          every change before anything is written.
        </p>
      </div>
      <BringInSheetButton
        worldId={worldId}
        actor={actor}
        label="Upload sheet"
        size="md"
      />
      <ul
        className="grid gap-1.5 text-sm text-muted-foreground"
        data-testid="actor-sheet-panel-explains"
      >
        <li>Values change to the new sheet&apos;s.</li>
        <li>New spells, features and items are added.</li>
        <li>Ones no longer on the sheet are removed.</li>
        <li>
          Hit points and other play values are kept unless you choose otherwise.
        </li>
        <li>Anything the world does not have yet waits for the Game Master.</li>
      </ul>
      <DndBeyondActorLink worldId={worldId} actor={actor} />
    </Card>
  );
}
