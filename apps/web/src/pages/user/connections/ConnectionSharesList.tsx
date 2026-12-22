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
 */
export function ConnectionSharesList({
  shares,
}: {
  shares: readonly ConnectionShare[];
}) {
  if (shares.length === 0) return null;
  return (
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
                  {request.askerName} · {TARGET_KIND_WORDS[request.targetKind]}{" "}
                  · {REQUEST_STATE_WORDS[request.state]} ·{" "}
                  {dateTime.format(new Date(request.createdAt))}
                </li>
              ))}
            </ul>
          )}
        </li>
      ))}
    </ul>
  );
}
