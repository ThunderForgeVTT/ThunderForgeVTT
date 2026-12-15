import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { SEO } from "@/components/seo/SEO";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import {
  approveConsent,
  declineConsent,
  getConsentRequest,
} from "@/api/assistants";
import type { AssistantConsentRequest } from "@/types/assistants";
import type { SeoConfig } from "@/types/seo";
import {
  checkConsent,
  perspectiveOptions,
  pickFromValue,
  valueOfPick,
  writingNote,
  type WorldPick,
} from "./assistants/consentForm";

export const connectAssistantPageSeo: SeoConfig = {
  title: "Connect an assistant",
  description: "Choose which of your worlds an AI assistant may reach.",
  canonicalPath: "/connect/assistant",
  noindex: true,
};

const SELECT_CLASS =
  "h-9 w-full min-w-0 max-w-full truncate rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50";

type Load =
  | { state: "loading" }
  | { state: "gone" }
  | { state: "failed"; message: string }
  | { state: "ready"; request: AssistantConsentRequest };

/**
 * Spec 107 US3: where a person decides whether an assistant may reach their
 * worlds, and as whom. The authorisation server sends them here with
 * `?request=<id>`; signing in comes first and returns here with it.
 *
 * Nothing on this page lets an assistant run the table: what it reaches is
 * what the person already may, and an assistant only ever helps them.
 */
export function ConnectAssistantPage() {
  const [params] = useSearchParams();
  const requestId = params.get("request") ?? "";
  const [load, setLoad] = useState<Load>(
    requestId ? { state: "loading" } : { state: "gone" },
  );
  const [picks, setPicks] = useState<Record<string, WorldPick>>({});
  const [kept, setKept] = useState<string[]>([]);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    if (!requestId) return;
    getConsentRequest(requestId)
      .then((request) => {
        if (!live) return;
        if (!request) {
          setLoad({ state: "gone" });
          return;
        }
        setKept(request.requestedScopes.map((s) => s.id));
        setLoad({ state: "ready", request });
      })
      .catch((e: unknown) => {
        if (live) {
          setLoad({
            state: "failed",
            message: e instanceof Error ? e.message : String(e),
          });
        }
      });
    return () => {
      live = false;
    };
  }, [requestId]);

  const check = useMemo(
    () =>
      load.state === "ready"
        ? checkConsent(load.request.worlds, picks, kept)
        : null,
    [load, picks, kept],
  );

  const go = async (decide: () => Promise<string>) => {
    setSending(true);
    setError(null);
    try {
      window.location.assign(await decide());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSending(false);
    }
  };

  return (
    <>
      <SEO {...connectAssistantPageSeo} />
      <Container>
        <main className="mx-auto grid max-w-2xl gap-6 py-8">
          {load.state === "loading" && (
            <p className="text-muted-foreground">Loading the request…</p>
          )}
          {load.state === "gone" && (
            <Card surface="stone" className="grid gap-2 p-6">
              <h1 className="text-xl font-semibold">This request has ended</h1>
              <p className="text-muted-foreground">
                It expired or was already answered. Start connecting again from
                your assistant.
              </p>
            </Card>
          )}
          {load.state === "failed" && (
            <p role="alert" className="text-destructive">
              {load.message}
            </p>
          )}
          {load.state === "ready" && (
            <ConsentForm
              request={load.request}
              picks={picks}
              setPick={(worldId, pick) =>
                setPicks((current) => ({ ...current, [worldId]: pick }))
              }
              kept={kept}
              setKept={setKept}
              problem={check?.error ?? null}
              error={error}
              sending={sending}
              onApprove={() =>
                check &&
                void go(() =>
                  approveConsent(load.request.id, check.grants, kept),
                )
              }
              onDecline={() => void go(() => declineConsent(load.request.id))}
            />
          )}
        </main>
      </Container>
    </>
  );
}

function ConsentForm({
  request,
  picks,
  setPick,
  kept,
  setKept,
  problem,
  error,
  sending,
  onApprove,
  onDecline,
}: {
  request: AssistantConsentRequest;
  picks: Record<string, WorldPick>;
  setPick: (worldId: string, pick: WorldPick) => void;
  kept: string[];
  setKept: (scopes: string[]) => void;
  problem: string | null;
  error: string | null;
  sending: boolean;
  onApprove: () => void;
  onDecline: () => void;
}) {
  return (
    <form
      className="grid gap-6"
      data-testid="assistant-consent"
      onSubmit={(e) => {
        e.preventDefault();
        onApprove();
      }}
    >
      <header className="grid gap-1">
        <h1 className="text-2xl font-semibold">
          Connect <span data-testid="consent-client">{request.clientName}</span>
        </h1>
        <p className="text-muted-foreground">
          It will act for you, reaching only what you can and only in the worlds
          you choose. When you decide, you go back to{" "}
          <strong data-testid="consent-redirect-host">
            {request.redirectHost}
          </strong>
          .
        </p>
      </header>

      <Card
        surface="stone"
        className="grid grid-cols-[minmax(0,1fr)] gap-4 p-6"
      >
        <h2 className="text-lg font-semibold">Which worlds, and as whom</h2>
        {request.worlds.length === 0 ? (
          <p className="text-muted-foreground" data-testid="consent-no-worlds">
            None of your worlds allows assistants like this one. A world&apos;s
            Game Master decides that in its settings.
          </p>
        ) : (
          <ul className="grid grid-cols-[minmax(0,1fr)] gap-3">
            {request.worlds.map((world) => {
              const pick = picks[world.worldId] ?? "none";
              const note = writingNote(world, pick, kept);
              const id = `consent-world-${world.worldId}`;
              return (
                <li
                  key={world.worldId}
                  className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1"
                >
                  <label htmlFor={id} className="font-medium break-words">
                    {world.name}
                  </label>
                  <select
                    id={id}
                    data-testid="consent-world"
                    data-world-name={world.name}
                    className={SELECT_CLASS}
                    value={valueOfPick(pick)}
                    onChange={(e) =>
                      setPick(world.worldId, pickFromValue(e.target.value))
                    }
                  >
                    {perspectiveOptions(world).map((option) => (
                      <option key={option.value} value={option.value}>
                        {option.label}
                      </option>
                    ))}
                  </select>
                  {note && (
                    <p className="text-sm break-words text-muted-foreground">
                      {note}
                    </p>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </Card>

      <Card
        surface="stone"
        className="grid grid-cols-[minmax(0,1fr)] gap-4 p-6"
      >
        <h2 className="text-lg font-semibold">What it may do</h2>
        <ul className="grid grid-cols-[minmax(0,1fr)] gap-2">
          {request.requestedScopes.map((scope) => (
            <li key={scope.id}>
              <label className="flex items-start gap-3">
                <Checkbox
                  data-testid={`consent-scope-${scope.id}`}
                  checked={kept.includes(scope.id)}
                  onCheckedChange={(checked) =>
                    setKept(
                      checked === true
                        ? [...kept, scope.id]
                        : kept.filter((s) => s !== scope.id),
                    )
                  }
                />
                <span className="min-w-0 [overflow-wrap:anywhere]">
                  {scope.explanation || scope.id}
                </span>
              </label>
            </li>
          ))}
        </ul>
        <p className="text-sm text-muted-foreground">
          Anything it writes is marked as written with an assistant&apos;s help.
          It never deletes, and never runs the game.
        </p>
      </Card>

      {(error ?? problem) && (
        <p role="alert" className="text-sm text-destructive">
          {error ?? problem}
        </p>
      )}

      <div className="flex flex-wrap gap-3">
        <Button
          type="submit"
          data-testid="consent-approve"
          disabled={sending || problem !== null}
        >
          Allow
        </Button>
        <Button
          type="button"
          variant="secondary"
          data-testid="consent-decline"
          disabled={sending}
          onClick={onDecline}
        >
          Decline
        </Button>
      </div>
    </form>
  );
}

export default ConnectAssistantPage;
