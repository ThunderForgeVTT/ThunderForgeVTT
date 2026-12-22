import { useCallback } from "react";
import { Badge } from "@thunderforge/ui/badge.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { LazyBoundary } from "@thunderforge/ui/lazy-boundary/LazyBoundary.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import type { ConnectionKind, Holding } from "./kinds";
import { ShareableContext } from "./shareable";
import {
  ConnectionReportContext,
  type ConnectionState,
  type ConnectionStatus,
} from "./useReportConnection";

/** FR-134: a state in words; the colour only repeats it. */
export const STATE_WORDS: Record<ConnectionState, string> = {
  connected: "Connected",
  not_set: "Not set",
  attention: "Needs attention",
};

const STATE_VARIANT = {
  connected: "success",
  not_set: "info",
  attention: "warning",
} as const;

/** What a holding is, said once beside what it holds (FR-130, FR-136). */
const HOLDING_TAG: Record<Holding, string> = {
  identifier: "Public",
  credential: "Secret, write-only",
  link: "Link",
};

/** A kind's status, or that its panel has not reported yet. */
export function ConnectionStateBadge({
  status,
  testId,
}: {
  status: ConnectionStatus | null | undefined;
  testId: string;
}) {
  if (!status) {
    return (
      <span
        className="text-sm text-muted-foreground"
        data-testid={testId}
        data-state="checking"
      >
        Checking…
      </span>
    );
  }
  return (
    <span data-state={status.state} data-testid={testId} className="contents">
      <StatusBadge variant={STATE_VARIANT[status.state]}>
        {STATE_WORDS[status.state]}
      </StatusBadge>
    </span>
  );
}

/** Moves focus to the control a primary action names (FR-135). */
export function focusTarget(id: string): void {
  const el = document.getElementById(id);
  if (!el) return;
  if (el.tabIndex < 0 && !el.hasAttribute("tabindex")) {
    el.setAttribute("tabindex", "-1");
  }
  el.scrollIntoView({ block: "center", behavior: "smooth" });
  el.focus({ preventScroll: true });
}

/**
 * Spec 118 US9: one kind on the Connections page. Its heading, status and
 * one primary action, what it keeps for the person, and its panel. The
 * panel reports the status (`useReportConnection`); this draws it.
 *
 * Spec 125 US6: while sharing is on, a kind that declares `shareable` says
 * so here, and its panel is handed the declaration (`useShareable`), which
 * is what turns on its per-connection share controls.
 */
export function ConnectionCard({
  kind,
  status,
  onReport,
  sharingOn = false,
}: {
  kind: ConnectionKind;
  status: ConnectionStatus | null | undefined;
  onReport: (anchor: string, status: ConnectionStatus | null) => void;
  /** Spec 125: the instance's `feature.connection_sharing`. */
  sharingOn?: boolean;
}) {
  const shareable = sharingOn ? kind.shareable : undefined;
  const { Section, anchor } = kind;
  const report = useCallback(
    (next: ConnectionStatus | null) => onReport(anchor, next),
    [onReport, anchor],
  );
  return (
    <section
      id={anchor}
      aria-labelledby={`${anchor}-heading`}
      data-testid={`connections-section-${anchor}`}
      className="grid min-w-0 scroll-mt-[calc(var(--app-header-h,5rem)+1rem)] gap-4 border-t border-border pt-6 first:border-t-0 first:pt-0"
    >
      <header className="grid min-w-0 gap-3">
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-3">
          <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
            <h3
              id={`${anchor}-heading`}
              tabIndex={-1}
              className="text-lg font-semibold text-balance outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              {kind.title}
            </h3>
            <ConnectionStateBadge
              status={status}
              testId={`connections-status-${anchor}`}
            />
          </div>
          {status ? (
            <Button
              variant={status.state === "connected" ? "secondary" : "primary"}
              className="min-h-11"
              data-testid={`connections-action-${anchor}`}
              onClick={() => focusTarget(status.action.target)}
            >
              {status.action.label}
            </Button>
          ) : null}
        </div>
        <p className="max-w-[65ch] text-muted-foreground">{kind.description}</p>
        {status?.summary ? (
          <p
            className="text-sm font-medium [overflow-wrap:anywhere]"
            data-testid={`connections-summary-${anchor}`}
          >
            {status.summary}
          </p>
        ) : null}
        <div className="grid gap-1">
          <p className="text-sm font-semibold">What it keeps</p>
          <ul
            className="grid gap-1.5"
            data-testid={`connections-holds-${anchor}`}
          >
            {kind.holds.map((held) => (
              <li
                key={`${held.kind}-${held.what}`}
                className="flex min-w-0 flex-wrap items-baseline gap-2 text-sm"
              >
                <Badge variant="outline" data-holding={held.kind}>
                  {HOLDING_TAG[held.kind]}
                </Badge>
                <span className="min-w-0 [overflow-wrap:anywhere]">
                  {held.what}
                </span>
              </li>
            ))}
          </ul>
        </div>
        {shareable ? (
          <p
            className="max-w-[65ch] text-sm text-muted-foreground"
            data-testid={`connections-shareable-${anchor}`}
          >
            You can share each one with a world you belong to, under your own
            rules, and stop at any time.
          </p>
        ) : null}
      </header>
      <ConnectionReportContext.Provider value={report}>
        <ShareableContext.Provider value={shareable}>
          <LazyBoundary
            what={kind.title}
            fallback={<p className="text-muted-foreground">Loading…</p>}
          >
            <Section />
          </LazyBoundary>
        </ShareableContext.Provider>
      </ConnectionReportContext.Provider>
    </section>
  );
}
