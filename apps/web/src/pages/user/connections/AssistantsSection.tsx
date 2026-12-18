import { useEffect, useId, useState } from "react";
import { ChevronDown } from "lucide-react";
import { useLocation } from "react-router-dom";
import { bytes } from "@/pages/user/assistants/bytes";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { useAssistantConnections } from "@/hooks/useAssistantConnections";
import type { AssistantConnection } from "@/types/assistants";
import { useReportConnection } from "./useReportConnection";

const GUIDE_URL =
  "https://github.com/mbround18/ThunderForgeVTT/blob/main/docs/guides/ai-assistants.md";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

function when(iso: string): string {
  return dateTime.format(new Date(iso));
}

/**
 * Spec 107 US3, as spec 114's Assistants section of the Connections page:
 * every assistant connected to this account, where it reaches and as whom,
 * what it has done lately, and a way to end it. A connection unused for 90
 * days ends by itself.
 *
 * The page draws the section's heading and description; this is its body.
 */
export function AssistantsSection() {
  const { connections, error, refetch, more, revoke } =
    useAssistantConnections();

  // US9 (FR-134, FR-135): an assistant is connected from its own app, so
  // with none the one action leads to how to connect one.
  useReportConnection(
    error
      ? {
          state: "attention",
          summary: "Couldn't load your assistants.",
          action: { label: "Retry", target: "assistants-retry" },
        }
      : connections === null
        ? null
        : connections.length === 0
          ? {
              state: "not_set",
              summary: "No assistant is connected.",
              action: { label: "How to connect one", target: "assistants-how" },
            }
          : {
              state: "connected",
              summary: `${connections.length} connected`,
              action: { label: "Review access", target: "assistants-list" },
            },
  );

  const disconnect = async (connection: AssistantConnection) => {
    if (
      !window.confirm(
        `Disconnect ${connection.clientName}? It loses access at once, and connecting it again needs your consent.`,
      )
    ) {
      return;
    }
    await revoke(connection.id);
  };

  return (
    <div className="grid min-w-0 gap-4">
      {error ? (
        <div className="flex flex-wrap items-center gap-3">
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
          <Button
            id="assistants-retry"
            variant="secondary"
            className="min-h-11"
            onClick={() => void refetch()}
          >
            Retry
          </Button>
        </div>
      ) : null}
      {connections === null && !error ? (
        <p className="text-muted-foreground">Loading…</p>
      ) : null}
      {connections?.length === 0 ? (
        <p className="text-muted-foreground" data-testid="assistants-none">
          No assistants are connected. The{" "}
          <a
            id="assistants-how"
            href={GUIDE_URL}
            className="underline"
            target="_blank"
            rel="noreferrer"
          >
            AI assistants guide
          </a>{" "}
          says how to connect one.
        </p>
      ) : null}
      {connections && connections.length > 0 ? (
        <div
          id="assistants-list"
          aria-label="Connected assistants"
          className="grid min-w-0 gap-4 outline-none"
        >
          {connections.map((connection) => (
            <AssistantCard
              key={connection.id}
              connection={connection}
              onDisconnect={() => void disconnect(connection)}
              onMore={() => more(connection)}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}

/** The address fragment that opens one assistant's card. */
export function assistantAnchor(id: string): string {
  return `assistant-${id}`;
}

function plural(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/**
 * One connected assistant. Collapsed to a summary row (its name, how many
 * worlds it reaches, when it was last used, Disconnect) so several fit on a
 * screen; Details opens what it may do, what it wrote and its recent calls.
 * The card starts open when the address names it, and stays open once
 * something inside it is used.
 */
function AssistantCard({
  connection,
  onDisconnect,
  onMore,
}: {
  connection: AssistantConnection;
  onDisconnect: () => void;
  onMore: () => Promise<void> | void;
}) {
  const { hash } = useLocation();
  const anchor = assistantAnchor(connection.id);
  const [toggled, setToggled] = useState<boolean | null>(null);
  const named = hash === `#${anchor}`;
  const open = toggled ?? named;
  // The panel loads after the page, so the browser's own jump to the
  // fragment finds nothing; bring the named card into view once it exists.
  useEffect(() => {
    if (named)
      document.getElementById(anchor)?.scrollIntoView({ block: "start" });
  }, [named, anchor]);
  const detailsId = useId();
  const worlds = connection.worlds.length;
  return (
    <Card
      id={anchor}
      surface="stone"
      className="grid min-w-0 scroll-mt-[calc(var(--app-header-h,5rem)+1rem)] gap-4 p-4 sm:p-6"
      data-testid="assistant-connection"
      data-open={open ? "true" : "false"}
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="grid min-w-0 flex-1 basis-48 gap-1">
          <h4 className="text-base font-semibold [overflow-wrap:anywhere]">
            {connection.clientName}
          </h4>
          <p
            className="text-sm text-muted-foreground"
            data-testid="assistant-summary"
          >
            {worlds === 0 ? "No worlds" : plural(worlds, "world", "worlds")} ·
            last used {when(connection.lastUsedAt)}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            variant="ghost"
            className="min-h-11 min-w-11"
            aria-expanded={open}
            aria-controls={detailsId}
            data-testid="assistant-details-toggle"
            onClick={() => setToggled(!open)}
          >
            Details
            <span className="sr-only"> for {connection.clientName}</span>
            <ChevronDown
              aria-hidden="true"
              className={`size-4 transition-transform motion-reduce:transition-none ${open ? "rotate-180" : ""}`}
            />
          </Button>
          <Button
            variant="secondary"
            className="min-h-11 min-w-11"
            data-testid="assistant-revoke"
            aria-label={`Disconnect ${connection.clientName}`}
            onClick={onDisconnect}
          >
            Disconnect
          </Button>
        </div>
      </div>
      <div
        id={detailsId}
        hidden={!open}
        className="grid min-w-0 gap-4"
        data-testid="assistant-details"
      >
        <p className="text-sm text-muted-foreground">
          Connected {when(connection.createdAt)}
        </p>
        <section className="grid min-w-0 gap-1">
          <h5 className="text-sm font-semibold">Worlds</h5>
          {worlds === 0 ? (
            <p className="text-sm text-muted-foreground">
              It no longer reaches any world.
            </p>
          ) : (
            <ul className="text-sm [overflow-wrap:anywhere]">
              {connection.worlds.map((world) => (
                <li key={world.worldId}>
                  {world.name} —{" "}
                  {world.perspective === "GAME_MASTER"
                    ? "as Game Master"
                    : `as ${world.character?.label ?? "a character"}`}
                </li>
              ))}
            </ul>
          )}
        </section>
        <section className="grid min-w-0 gap-1">
          <h5 className="text-sm font-semibold">What it may do</h5>
          <ul className="list-disc ps-5 text-sm [overflow-wrap:anywhere]">
            {connection.scopes.map((scope) => (
              <li key={scope.id}>{scope.explanation || scope.id}</li>
            ))}
          </ul>
        </section>
        <section className="grid min-w-0 gap-1">
          <h5 className="text-sm font-semibold">What it wrote</h5>
          <p className="text-sm text-muted-foreground">
            {connection.usage.contentWrites} writes,{" "}
            {bytes(connection.usage.bytesWritten)} in all,{" "}
            {bytes(connection.usage.thisMonthBytes)} this month.
          </p>
        </section>
        <section className="grid min-w-0 gap-1">
          <h5 className="text-sm font-semibold">Recent calls</h5>
          {connection.recentCalls.calls.length === 0 ? (
            <p className="text-sm text-muted-foreground">None yet.</p>
          ) : (
            <ul className="grid gap-0.5 text-sm [overflow-wrap:anywhere]">
              {connection.recentCalls.calls.map((call, i) => (
                <li key={`${call.at}-${i}`}>
                  <code>{call.tool}</code> — {call.outcome}, {when(call.at)}
                </li>
              ))}
            </ul>
          )}
          {connection.recentCalls.nextCursor ? (
            <Button
              variant="ghost"
              className="min-h-11 justify-self-start"
              onClick={() => {
                setToggled(true);
                void onMore();
              }}
            >
              Show more
            </Button>
          ) : null}
        </section>
      </div>
    </Card>
  );
}

export default AssistantsSection;
