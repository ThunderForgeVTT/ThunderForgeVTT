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
  type ConnectionShareRules,
  type ShareConnectionInput,
  type ShareRunMode,
  type ShareTargets,
  type ShareableKind,
  type WorldSummary,
} from "@/api/connectionSharing";
import { TARGET_WORDS } from "./shareWords";

/**
 * Spec 125 (contracts/ui.md): share one connection with a world. Defaults:
 * run at once, no daily limit, their own characters' portraits and tokens,
 * your own pictures first.
 */
export interface ShareConnectionDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  kind: ShareableKind;
  connectionId: string;
  connectionName: string;
  loadWorlds: () => Promise<WorldSummary[]>;
  onShare: (input: ShareConnectionInput) => Promise<unknown>;
}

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
}: ShareConnectionDialogProps) {
  const [worlds, setWorlds] = useState<WorldSummary[] | null>(null);
  const [worldId, setWorldId] = useState("");
  const [rules, setRules] = useState<ConnectionShareRules>(DEFAULT_SHARE_RULES);
  const [cap, setCap] = useState("");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    let live = true;
    loadWorlds()
      .then((found) => {
        if (!live) return;
        setWorlds(found);
        setWorldId((current) => current || found[0]?.id || "");
      })
      .catch((e: unknown) => {
        if (live) setRefusal(e instanceof Error ? e.message : String(e));
      });
    return () => {
      live = false;
    };
  }, [open, loadWorlds]);

  const capValue = cap.trim() === "" ? null : Number(cap);
  const capValid =
    capValue === null || (Number.isInteger(capValue) && capValue >= 1);

  const submit = async () => {
    setRefusal(null);
    setBusy(true);
    try {
      await onShare({
        kind,
        connectionId,
        worldId,
        rules: { ...rules, dailyCap: capValue },
      });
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
          <DialogTitle>Share {connectionName} with a world</DialogTitle>
          <DialogDescription>
            Members of the world can make pictures on it. Each request sends its
            description to your computer; you never see their pictures.
          </DialogDescription>
        </DialogHeader>

        <div className="grid gap-4">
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
                <option key={world.id} value={world.id}>
                  {world.name}
                </option>
              ))}
            </select>
          </div>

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
            disabled={busy || worldId === "" || !capValid}
            onClick={() => void submit()}
            data-testid="share-connection-submit"
          >
            Share
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export default ShareConnectionDialog;
