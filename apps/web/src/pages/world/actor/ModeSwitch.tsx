/**
 * Spec 120 FR-002: View | Edit, one control that always says which mode is
 * on. Two buttons in a group, the current one pressed; each goes to its
 * mode's address, so the back button leaves edit mode and links keep
 * working. Only drawn for someone who may edit.
 */
import { useNavigate } from "react-router-dom";
import { cn } from "@/lib/utils";
import {
  characterPath,
  type CharacterMode,
} from "@/pages/world/actor/characterPage";

const MODES: { id: CharacterMode; label: string }[] = [
  { id: "view", label: "View" },
  { id: "edit", label: "Edit" },
];

export function ModeSwitch({
  worldId,
  actorId,
  mode,
  fromPlayers,
}: {
  worldId: string;
  actorId: string;
  mode: CharacterMode;
  fromPlayers: boolean;
}) {
  const navigate = useNavigate();
  return (
    <div
      role="group"
      aria-label="Mode"
      className="inline-flex shrink-0 rounded-lg border border-border bg-muted/40 p-0.5"
      data-testid="actor-mode-switch"
    >
      {MODES.map(({ id, label }) => {
        const current = id === mode;
        return (
          <button
            key={id}
            type="button"
            aria-pressed={current}
            onClick={() => {
              if (!current) {
                navigate(characterPath(worldId, actorId, id, fromPlayers));
              }
            }}
            className={cn(
              "min-h-9 min-w-16 rounded-md px-3 text-sm font-medium transition-colors duration-150 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
              current
                ? "bg-background text-foreground shadow-sm"
                : "text-muted-foreground hover:text-foreground",
            )}
            data-testid={`actor-mode-${id}`}
          >
            {label}
          </button>
        );
      })}
    </div>
  );
}
