import { useCallback, useEffect, useState } from "react";
import { SEO } from "@/components/seo/SEO";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  getMoreCalls,
  getMyAssistantConnections,
  revokeAssistantConnection,
} from "@/api/assistants";
import type { AssistantConnection } from "@/types/assistants";
import type { SeoConfig } from "@/types/seo";

export const assistantsSettingsPageSeo: SeoConfig = {
  title: "Connected assistants",
  description:
    "The AI assistants connected to your account, and what they did.",
  canonicalPath: "/settings/assistants",
  noindex: true,
};

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

function when(iso: string): string {
  return dateTime.format(new Date(iso));
}

function bytes(n: number): string {
  if (n < 1024) return `${n} bytes`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

/**
 * Spec 107 US3: every assistant connected to this account, where it
 * reaches and as whom, what it has done lately, and a way to end it.
 * A connection unused for 90 days ends by itself.
 */
export function AssistantsSettingsPage() {
  const [connections, setConnections] = useState<AssistantConnection[] | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    getMyAssistantConnections()
      .then(setConnections)
      .catch((e: unknown) =>
        setError(e instanceof Error ? e.message : String(e)),
      );
  }, []);

  useEffect(load, [load]);

  const revoke = async (connection: AssistantConnection) => {
    if (
      !window.confirm(
        `Disconnect ${connection.clientName}? It loses access at once, and connecting it again needs your consent.`,
      )
    ) {
      return;
    }
    try {
      await revokeAssistantConnection(connection.id);
      load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const more = async (connection: AssistantConnection) => {
    const cursor = connection.recentCalls.nextCursor;
    if (!cursor) return;
    const page = await getMoreCalls(connection.id, cursor);
    setConnections((current) =>
      (current ?? []).map((c) =>
        c.id === connection.id
          ? {
              ...c,
              recentCalls: {
                calls: [...c.recentCalls.calls, ...page.calls],
                nextCursor: page.nextCursor,
              },
            }
          : c,
      ),
    );
  };

  return (
    <>
      <SEO {...assistantsSettingsPageSeo} />
      <Container>
        <main className="grid gap-6 py-8">
          <header className="grid gap-1">
            <h1 className="text-2xl font-semibold">Connected assistants</h1>
            <p className="text-sm text-muted-foreground">
              Assistants you have connected act for you: they reach only the
              worlds you chose, and only what you may see there. One unused for
              90 days is disconnected by itself.
            </p>
          </header>
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}
          {connections === null && !error && (
            <p className="text-muted-foreground">Loading…</p>
          )}
          {connections?.length === 0 && (
            <p className="text-muted-foreground" data-testid="assistants-none">
              No assistants are connected.
            </p>
          )}
          {connections?.map((connection) => (
            <Card
              key={connection.id}
              surface="stone"
              className="grid gap-4 p-6"
              data-testid="assistant-connection"
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="grid gap-1">
                  <h2 className="text-lg font-semibold">
                    {connection.clientName}
                  </h2>
                  <p className="text-sm text-muted-foreground">
                    Connected {when(connection.createdAt)} · last used{" "}
                    {when(connection.lastUsedAt)}
                  </p>
                </div>
                <Button
                  variant="secondary"
                  data-testid="assistant-revoke"
                  onClick={() => void revoke(connection)}
                >
                  Disconnect
                </Button>
              </div>
              <section className="grid gap-1">
                <h3 className="text-sm font-semibold">Worlds</h3>
                {connection.worlds.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    It no longer reaches any world.
                  </p>
                ) : (
                  <ul className="text-sm">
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
              <section className="grid gap-1">
                <h3 className="text-sm font-semibold">What it may do</h3>
                <ul className="list-disc ps-5 text-sm">
                  {connection.scopes.map((scope) => (
                    <li key={scope.id}>{scope.explanation || scope.id}</li>
                  ))}
                </ul>
              </section>
              <section className="grid gap-1">
                <h3 className="text-sm font-semibold">What it wrote</h3>
                <p className="text-sm text-muted-foreground">
                  {connection.usage.contentWrites} writes,{" "}
                  {bytes(connection.usage.bytesWritten)} in all,{" "}
                  {bytes(connection.usage.thisMonthBytes)} this month.
                </p>
              </section>
              <section className="grid gap-1">
                <h3 className="text-sm font-semibold">Recent calls</h3>
                {connection.recentCalls.calls.length === 0 ? (
                  <p className="text-sm text-muted-foreground">None yet.</p>
                ) : (
                  <ul className="grid gap-0.5 text-sm">
                    {connection.recentCalls.calls.map((call, i) => (
                      <li key={`${call.at}-${i}`}>
                        <code>{call.tool}</code> — {call.outcome},{" "}
                        {when(call.at)}
                      </li>
                    ))}
                  </ul>
                )}
                {connection.recentCalls.nextCursor && (
                  <Button
                    variant="ghost"
                    className="justify-self-start"
                    onClick={() => void more(connection)}
                  >
                    Show more
                  </Button>
                )}
              </section>
            </Card>
          ))}
        </main>
      </Container>
    </>
  );
}

export default AssistantsSettingsPage;
