import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import {
  DEFAULT_SHARE_RULES,
  type ConnectionShare,
  type ConnectionShareRules,
  type ShareConnectionInput,
  type ShareRunMode,
  type ShareTargets,
  type ShareableKind,
  type ShareableWorld,
} from "@/api/connectionSharing";
import { TARGET_WORDS } from "./shareWords";

/**
 * Spec 125 (contracts/ui.md): share one connection with a world. Defaults:
 * run at once, no daily limit, their own characters' portraits and tokens,
 * your own pictures first. Given `editing`, it changes that share's rules
 * instead (its world fixed). A world whose Game Master turned sharing off
 * is listed, disabled, saying so.
 */
export interface ShareConnectionDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  kind: ShareableKind;
  connectionId: string;
  connectionName: string;
  loadWorlds: () => Promise<ShareableWorld[]>;
  onShare: (input: ShareConnectionInput) => Promise<unknown>;
  /** The share whose rules are being changed. */
  editing?: ConnectionShare | null;
  onUpdate?: (shareId: string, rules: ConnectionShareRules) => Promise<unknown>;
}

export const SHARING_OFF_WORDS = "The Game Master turned sharing off here";

const RUN_MODES: { value: ShareRunMode; label: string }[] = [
  { value: "AT_ONCE", label: "Run at once" },
  { value: "WAITS_FOR_APPROVAL", label: "Wait for my approval" },
];

const TARGETS: ShareTargets[] = ["OWN_CHARACTERS", "WHAT_THEY_MAY_CHANGE"];

export function ShareConnectionDialog({
  open,
  onOpenChange,
  kind,
  connectionId,
  connectionName,
  loadWorlds,
  onShare,
  editing,
  onUpdate,
}: ShareConnectionDialogProps) {
  const [worlds, setWorlds] = useState<ShareableWorld[] | null>(null);
  const [worldId, setWorldId] = useState("");
  const [rules, setRules] = useState<ConnectionShareRules>(
    editing?.rules ?? DEFAULT_SHARE_RULES,
  );
  const [cap, setCap] = useState(
    editing?.rules.dailyCap != null ? String(editing.rules.dailyCap) : "",
  );
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open || editing) return;
    let live = true;
    loadWorlds()
      .then((found) => {
        if (!live) return;
        setWorlds(found);
        setWorldId(
          (current) => current || found.find((w) => w.sharingAllowed)?.id || "",
        );
      })
      .catch((e: unknown) => {
        if (live) setRefusal(e instanceof Error ? e.message : String(e));
      });
    return () => {
      live = false;
    };
  }, [open, loadWorlds, editing]);

  const capValue = cap.trim() === "" ? null : Number(cap);
  const capValid =
    capValue === null || (Number.isInteger(capValue) && capValue >= 1);

  const submit = async () => {
    setRefusal(null);
    setBusy(true);
    try {
      if (editing && onUpdate) {
        await onUpdate(editing.id, { ...rules, dailyCap: capValue });
      } else {
        await onShare({
          kind,
          connectionId,
          worldId,
          rules: { ...rules, dailyCap: capValue },
        });
      }
      onOpenChange(false);
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent data-testid="share-connection-dialog">
        <DialogHeader>
          <DialogTitle>
            {editing
              ? `Change how ${connectionName} is shared with ${editing.world.name}`
              : `Share ${connectionName} with a world`}
          </DialogTitle>
          <DialogDescription>
            Members of the world can make pictures on it. Each request sends its
            description to your computer; you never see their pictures.
          </DialogDescription>
        </DialogHeader>

        <div className="grid gap-4">
          {editing ? null : (
            <div className="grid gap-1">
              <Label htmlFor="share-connection-world">World</Label>
              <select
                id="share-connection-world"
                data-testid="share-connection-world"
                className="h-9 rounded-lg border border-input bg-transparent px-2 text-sm"
                value={worldId}
                disabled={worlds === null}
                onChange={(e) => setWorldId(e.target.value)}
              >
                {worlds === null ? <option value="">Loading…</option> : null}
                {worlds?.length === 0 ? (
                  <option value="">You belong to no world yet</option>
                ) : null}
                {worlds?.map((world) => (
                  <option
                    key={world.id}
                    value={world.id}
                    disabled={!world.sharingAllowed}
                  >
                    {world.sharingAllowed
                      ? world.name
                      : `${world.name} — ${SHARING_OFF_WORDS}`}
                  </option>
                ))}
              </select>
              {worlds?.some((w) => !w.sharingAllowed) ? (
                <p
                  className="text-xs text-muted-foreground"
                  data-testid="share-connection-worlds-off"
                >
                  Worlds marked “{SHARING_OFF_WORDS}” cannot be chosen.
                </p>
              ) : null}
            </div>
          )}

          <fieldset className="grid gap-1">
            <legend className="mb-1 text-sm font-medium">Requests</legend>
            {RUN_MODES.map((mode) => (
              <label
                key={mode.value}
                className="flex items-center gap-2 text-sm"
              >
                <input
                  type="radio"
                  name="share-run-mode"
                  checked={rules.runMode === mode.value}
                  onChange={() => setRules({ ...rules, runMode: mode.value })}
                />
                {mode.label}
              </label>
            ))}
          </fieldset>

          <fieldset className="grid gap-1">
            <legend className="mb-1 text-sm font-medium">
              What they may ask for
            </legend>
            {TARGETS.map((targets) => (
              <label key={targets} className="flex items-center gap-2 text-sm">
                <input
                  type="radio"
                  name="share-targets"
                  checked={rules.targets === targets}
                  onChange={() => setRules({ ...rules, targets })}
                />
                {TARGET_WORDS[targets]}
              </label>
            ))}
          </fieldset>

          <div className="grid gap-1">
            <Label htmlFor="share-connection-cap">
              Pictures a day for each member
            </Label>
            <Input
              id="share-connection-cap"
              data-testid="share-connection-cap"
              inputMode="numeric"
              placeholder="No limit"
              value={cap}
              onChange={(e) => setCap(e.target.value)}
              aria-invalid={!capValid}
            />
          </div>

          <label className="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={rules.sharerFirst}
              onChange={(e) =>
                setRules({ ...rules, sharerFirst: e.target.checked })
              }
            />
            My own pictures go first
          </label>

          {refusal ? (
            <p role="alert" className="text-sm text-destructive">
              {refusal}
            </p>
          ) : null}
        </div>

        <DialogFooter>
          <Button
            type="button"
            variant="secondary"
            onClick={() => onOpenChange(false)}
          >
            Cancel
          </Button>
          <Button
            type="button"
            disabled={busy || (!editing && worldId === "") || !capValid}
            onClick={() => void submit()}
            data-testid="share-connection-submit"
          >
            {editing ? "Save" : "Share"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export default ShareConnectionDialog;
