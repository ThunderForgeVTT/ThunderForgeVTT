import { Suspense, useState, type FormEvent } from "react";
import { ChevronDown, Plus, Skull, Sparkles } from "lucide-react";
import { useNavigate } from "react-router-dom";
import {
  LazyBestiaryDialog,
  LazyQuickNpcDialog,
} from "@/pages/world/actor/heroBuilderLazy";
import { createOfferedCharacter } from "@/pages/world/players/createOfferedCharacter";
import { Button } from "@thunderforge/ui/button.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@thunderforge/ui/dropdown-menu.tsx";
import { Input } from "@thunderforge/ui/input.tsx";

function NewCharacterDialog({
  worldId,
  onClose,
  onMade,
}: {
  worldId: string;
  onClose: () => void;
  onMade: (label: string, warning: string | null) => void;
}) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const label = name.trim();
    if (!label) {
      setError("Give the character a name.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const { offerError } = await createOfferedCharacter(worldId, label);
      onMade(label, offerError);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "That didn't work.");
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent className="sm:max-w-md" data-testid="new-character-dialog">
        <form className="grid gap-4" onSubmit={(event) => void submit(event)}>
          <DialogHeader>
            <DialogTitle>New player character</DialogTitle>
            <DialogDescription>
              Players without a character can pick it right away.
            </DialogDescription>
          </DialogHeader>
          <label className="grid gap-1.5 text-sm font-medium">
            Name
            <Input
              value={name}
              maxLength={120}
              autoComplete="off"
              aria-invalid={error ? true : undefined}
              onChange={(event) => setName(event.target.value)}
              data-testid="new-character-dialog-name"
            />
          </label>
          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={onClose}
            >
              Cancel
            </Button>
            <Button
              type="submit"
              disabled={busy}
              data-testid="new-character-dialog-submit"
            >
              {busy ? "Making…" : "Make character"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** What a Game Master makes here, beside the page's heading. */
export function NewActorActions({
  worldId,
  gameSystemId,
  onMade,
}: {
  worldId: string;
  gameSystemId: string | null | undefined;
  /** New actors are in the world; `warning` when one is not quite ready. */
  onMade: (label: string, warning?: string | null) => void;
}) {
  const navigate = useNavigate();
  const [open, setOpen] = useState<"bestiary" | "quick" | "character" | null>(
    null,
  );
  const onOpenChange = (next: boolean) => {
    if (!next) setOpen(null);
  };
  return (
    <div className="flex flex-wrap gap-2 max-sm:w-full max-sm:[&>button]:min-h-11 max-sm:[&>button]:flex-1 max-sm:[&>button]:whitespace-nowrap">
      <Button
        variant="outline"
        onClick={() => setOpen("bestiary")}
        data-testid="bestiary"
      >
        <Skull aria-hidden="true" />
        Bestiary
      </Button>
      <Button
        variant="outline"
        onClick={() => setOpen("quick")}
        data-testid="quick-npc"
      >
        <Sparkles aria-hidden="true" />
        Quick NPC
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button className="max-sm:basis-full!" data-testid="new-actor">
            <Plus aria-hidden="true" />
            New actor
            <ChevronDown aria-hidden="true" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className="w-auto max-sm:[&_[role=menuitem]]:min-h-10"
        >
          <DropdownMenuItem
            onSelect={() => setOpen("character")}
            data-testid="new-character"
          >
            Player character
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() =>
              void navigate(`/world/${worldId}/compendium/npc/new`)
            }
            data-testid="new-npc-link"
          >
            NPC
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {open === "character" ? (
        <NewCharacterDialog
          worldId={worldId}
          onClose={() => setOpen(null)}
          onMade={onMade}
        />
      ) : null}
      <Suspense fallback={null}>
        {open === "quick" ? (
          <LazyQuickNpcDialog
            open
            worldId={worldId}
            onOpenChange={onOpenChange}
            onCreated={(actor) => onMade(actor.label)}
          />
        ) : null}
        {open === "bestiary" ? (
          <LazyBestiaryDialog
            open
            worldId={worldId}
            gameSystemId={gameSystemId ?? undefined}
            onOpenChange={onOpenChange}
            onCreated={(monsters) =>
              onMade(
                monsters.length === 1
                  ? monsters[0]!.actor.label
                  : `${monsters.length} NPCs`,
              )
            }
          />
        ) : null}
      </Suspense>
    </div>
  );
}
