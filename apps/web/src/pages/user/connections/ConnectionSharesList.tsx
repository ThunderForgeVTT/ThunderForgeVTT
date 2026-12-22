import { useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import type { ConnectionShare } from "@/api/connectionSharing";
import {
  REQUEST_STATE_WORDS,
  TARGET_KIND_WORDS,
  rulesInWords,
} from "./shareWords";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/**
 * Spec 125 (contracts/ui.md): one connection's shares, each with its world,
 * its rules and its recent requests: who asked, for what kind of picture,
 * and how it stands. Never the description, never the picture (FR-020).
 * Each can be paused or resumed, changed, or stopped (with a confirm).
 */
export function ConnectionSharesList({
  shares,
  onEdit,
  onPause,
  onStop,
}: {
  shares: readonly ConnectionShare[];
  onEdit?: (share: ConnectionShare) => void;
  onPause?: (share: ConnectionShare, paused: boolean) => Promise<unknown>;
  onStop?: (share: ConnectionShare) => Promise<unknown>;
}) {
  const [confirming, setConfirming] = useState<string | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (shares.length === 0) return null;
  const run = async (action: () => Promise<unknown>) => {
    setRefusal(null);
    setBusy(true);
    try {
      await action();
      setConfirming(null);
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      {refusal ? (
        <p role="alert" className="text-sm text-destructive">
          {refusal}
        </p>
      ) : null}
      <ul className="grid min-w-0 gap-2" aria-label="Shared with">
        {shares.map((share) => (
          <li
            key={share.id}
            className="grid min-w-0 gap-1 rounded-md border border-border p-3"
            data-testid={`share-row-${share.id}`}
          >
            <p className="text-sm font-medium [overflow-wrap:anywhere]">
              Shared with {share.world.name}
              {share.paused ? " · paused" : ""}
            </p>
            <p className="text-xs text-muted-foreground">
              {rulesInWords(share.rules)}
            </p>
            {onEdit || onPause || onStop ? (
              <div className="flex flex-wrap gap-2">
                {onPause ? (
                  <Button
                    variant="secondary"
                    className="min-h-11"
                    disabled={busy}
                    data-testid={`share-pause-${share.id}`}
                    onClick={() =>
                      void run(() => onPause(share, !share.paused))
                    }
                  >
                    {share.paused ? "Resume" : "Pause"}
                  </Button>
                ) : null}
                {onEdit ? (
                  <Button
                    variant="secondary"
                    className="min-h-11"
                    disabled={busy}
                    data-testid={`share-edit-${share.id}`}
                    onClick={() => onEdit(share)}
                  >
                    Edit
                  </Button>
                ) : null}
                {onStop && confirming !== share.id ? (
                  <Button
                    variant="secondary"
                    className="min-h-11"
                    disabled={busy}
                    data-testid={`share-stop-${share.id}`}
                    onClick={() => setConfirming(share.id)}
                  >
                    Stop sharing
                  </Button>
                ) : null}
              </div>
            ) : null}
            {onStop && confirming === share.id ? (
              <div
                className="grid gap-2 rounded-md bg-muted p-2"
                role="group"
                aria-label={`Stop sharing with ${share.world.name}`}
              >
                <p className="text-sm">
                  Stop sharing with {share.world.name}? Requests not yet started
                  end, and their askers are told. Pictures already being made
                  finish.
                </p>
                <div className="flex flex-wrap gap-2">
                  <Button
                    variant="danger"
                    className="min-h-11"
                    disabled={busy}
                    data-testid={`share-stop-confirm-${share.id}`}
                    onClick={() => void run(() => onStop(share))}
                  >
                    Stop sharing
                  </Button>
                  <Button
                    variant="secondary"
                    className="min-h-11"
                    disabled={busy}
                    onClick={() => setConfirming(null)}
                  >
                    Keep sharing
                  </Button>
                </div>
              </div>
            ) : null}
            {share.recentRequests.length === 0 ? (
              <p className="text-xs text-muted-foreground">No requests yet.</p>
            ) : (
              <ul className="grid gap-0.5 text-xs" aria-label="Recent requests">
                {share.recentRequests.map((request) => (
                  <li
                    key={request.id}
                    data-testid={`share-request-${request.id}`}
                    className="[overflow-wrap:anywhere]"
                  >
                    {request.askerName} ·{" "}
                    {TARGET_KIND_WORDS[request.targetKind]} ·{" "}
                    {REQUEST_STATE_WORDS[request.state]} ·{" "}
                    {dateTime.format(new Date(request.createdAt))}
                  </li>
                ))}
              </ul>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}
