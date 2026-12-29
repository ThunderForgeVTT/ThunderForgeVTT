import { lazy, Suspense, useState } from "react";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import type { ConnectionShare } from "@/api/connectionSharing";
import { useConnectionShares } from "@/hooks/useConnectionShares";
import { useLocalAiKeys } from "@/hooks/useLocalAiKeys";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { FEATURE_PICTURE_REFERENCES } from "@/api/featureFlags";
import {
  leaveOutLabel,
  referencesLabel,
} from "@/components/images/promptGuidance";
import { ConnectionSharesList } from "./ConnectionSharesList";
import { useShareable } from "./shareable";
import { useReportConnection } from "./useReportConnection";

const ShareConnectionDialog = lazy(
  retryImport(() => import("./ShareConnectionDialog")),
);

const GUIDE_URL =
  "https://github.com/mbround18/ThunderForgeVTT/blob/main/docs/guides/local-ai-suite.md";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/**
 * Spec 112 US4, as spec 114's Local AI suites section of the Connections
 * page: connect a generator (a worker key, shown once), see which are
 * connected, revoke one. Generating happens on the person's own machine;
 * nothing here runs a model.
 *
 * The page shows this section only while image generation is switched on
 * (FR-005), so it has no flag check of its own.
 *
 * Spec 125: while connection sharing is on, each generator can be shared
 * with a world, and lists its shares and their recent requests.
 */
export function LocalAiSuitesSection() {
  const { keys, error, refetch, create, revoke } = useLocalAiKeys();
  const referencesOn = useFeatureFlag(FEATURE_PICTURE_REFERENCES);
  const [name, setName] = useState("");
  const [secret, setSecret] = useState<string | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  // Spec 125 (FR-040): how this kind is shared, from its declaration,
  // handed down by its card while sharing is on.
  const SHAREABLE = useShareable();
  const canShare = SHAREABLE !== undefined;
  const sharing = useConnectionShares(canShare);
  const [sharingKey, setSharingKey] = useState<{
    id: string;
    name: string;
    editing?: ConnectionShare;
  } | null>(null);

  // US9 (FR-134, FR-135): a paired generator is connected whether or not
  // its computer is on right now; the summary says how many are running.
  const running = keys?.filter((key) => key.connected).length ?? 0;
  useReportConnection(
    error
      ? {
          state: "attention",
          summary: "Couldn't load your generators.",
          action: { label: "Retry", target: "local-ai-retry" },
        }
      : keys === null
        ? null
        : keys.length === 0
          ? {
              state: "not_set",
              summary: "No generator is paired.",
              action: { label: "Make a key", target: "local-ai-key-name" },
            }
          : running === 0
            ? {
                state: "connected",
                summary: `${keys.length} paired, none running right now`,
                action: { label: "How to start it", target: "local-ai-how" },
              }
            : {
                state: "connected",
                summary: `${running} of ${keys.length} running`,
                action: { label: "Pair another", target: "local-ai-key-name" },
              },
  );

  const connect = async () => {
    setRefusal(null);
    setMaking(true);
    try {
      setSecret(await create(name.trim()));
      setName("");
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    } finally {
      setMaking(false);
    }
  };

  const disconnect = async (id: string, keyName: string) => {
    if (
      !window.confirm(
        `Disconnect ${keyName}? Its key stops working at once, and a picture it is making stops.`,
      )
    ) {
      return;
    }
    try {
      await revoke(id);
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div className="grid min-w-0 gap-4">
      <p className="text-sm text-muted-foreground">
        ThunderForge's local AI suite runs on your own graphics card and
        connects to this instance with a key you make here; nothing is generated
        on the server. See the{" "}
        <a
          id="local-ai-how"
          href={GUIDE_URL}
          className="underline"
          target="_blank"
          rel="noreferrer"
        >
          local AI suite guide
        </a>{" "}
        for what you need and how to start it.
      </p>

      <Card surface="stone" className="grid min-w-0 gap-3 p-4 sm:p-6">
        <h4 className="text-base font-semibold">Connect a generator</h4>
        <div className="grid gap-1">
          <Label htmlFor="local-ai-key-name">Name it</Label>
          <Input
            id="local-ai-key-name"
            data-testid="local-ai-key-name"
            maxLength={60}
            placeholder="desktop"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </div>
        <Button
          className="min-h-11 justify-self-start"
          disabled={making || name.trim() === ""}
          data-testid="local-ai-key-create"
          onClick={() => void connect()}
        >
          Make a key
        </Button>
        {refusal ? (
          <p role="alert" className="text-sm text-destructive">
            {refusal}
          </p>
        ) : null}
        {secret ? (
          <div className="grid min-w-0 gap-2" data-testid="local-ai-key-secret">
            <p className="text-sm">
              Put this key in the suite's <code>.env</code> as{" "}
              <code>THUNDERFORGE_LOCAL_AI_KEY</code>. It is shown only now.
            </p>
            <code
              className="rounded bg-secondary p-2 text-sm [overflow-wrap:anywhere]"
              data-testid="local-ai-key-secret-value"
            >
              {secret}
            </code>
            <Button
              variant="ghost"
              size="sm"
              icon="copy"
              className="min-h-11 min-w-11 justify-self-start"
              onClick={() => void navigator.clipboard?.writeText(secret)}
            >
              Copy
            </Button>
          </div>
        ) : null}
      </Card>

      {error ? (
        <div className="flex flex-wrap items-center gap-3">
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
          <Button
            id="local-ai-retry"
            variant="secondary"
            className="min-h-11"
            onClick={() => void refetch()}
          >
            Retry
          </Button>
        </div>
      ) : null}
      {keys === null && !error ? (
        <p className="text-muted-foreground">Loading…</p>
      ) : null}
      {keys?.length === 0 ? (
        <p className="text-muted-foreground" data-testid="local-ai-none">
          No generator is connected. Make a key above to connect one.
        </p>
      ) : null}
      {keys?.map((key) => (
        <Card
          key={key.id}
          surface="stone"
          className="flex min-w-0 flex-wrap items-start justify-between gap-3 p-4 sm:p-6"
          data-testid="local-ai-key"
          data-connected={key.connected ? "true" : "false"}
        >
          <div className="grid min-w-0 gap-1">
            <h4 className="text-base font-semibold [overflow-wrap:anywhere]">
              {key.name}
            </h4>
            <p
              className="text-sm text-muted-foreground [overflow-wrap:anywhere]"
              data-testid="local-ai-key-state"
            >
              {key.connected ? "Connected" : "Not connected"}
              {key.reportedModelLabel ? ` · ${key.reportedModelLabel}` : ""}
              {leaveOutLabel(key.reportedNegativePrompt)
                ? ` · ${leaveOutLabel(key.reportedNegativePrompt)}`
                : ""}
              {key.lastSeenAt
                ? ` · last seen ${dateTime.format(new Date(key.lastSeenAt))}`
                : " · never seen"}
            </p>
            {referencesOn && referencesLabel(key.references) ? (
              <p
                className="text-sm text-muted-foreground"
                data-testid="local-ai-key-references"
              >
                {referencesLabel(key.references)}
              </p>
            ) : null}
          </div>
          <div className="flex flex-wrap gap-2">
            {canShare ? (
              <Button
                variant="secondary"
                className="min-h-11 min-w-11"
                data-testid={`share-connection-${key.id}`}
                aria-label={`Share ${key.name} with a world`}
                onClick={() => setSharingKey({ id: key.id, name: key.name })}
              >
                Share with a world
              </Button>
            ) : null}
            <Button
              variant="secondary"
              className="min-h-11 min-w-11"
              data-testid="local-ai-key-revoke"
              aria-label={`Disconnect ${key.name}`}
              onClick={() => void disconnect(key.id, key.name)}
            >
              Disconnect
            </Button>
          </div>
          {canShare ? (
            <div className="basis-full">
              <ConnectionSharesList
                shares={(sharing.shares ?? []).filter(
                  (share) =>
                    share.connectionId === key.id &&
                    share.kind === SHAREABLE?.kind,
                )}
                onEdit={(share) =>
                  setSharingKey({ id: key.id, name: key.name, editing: share })
                }
                onPause={(share, paused) =>
                  sharing.update(share.id, { paused })
                }
                onStop={(share) => sharing.stop(share.id)}
              />
            </div>
          ) : null}
        </Card>
      ))}
      {canShare && SHAREABLE && sharingKey ? (
        <Suspense fallback={null}>
          <ShareConnectionDialog
            open
            onOpenChange={(next) => {
              if (!next) setSharingKey(null);
            }}
            kind={SHAREABLE.kind}
            connectionId={sharingKey.id}
            connectionName={sharingKey.name}
            loadWorlds={sharing.loadWorlds}
            onShare={sharing.share}
            editing={sharingKey.editing ?? null}
            onUpdate={(shareId, rules) => sharing.update(shareId, { rules })}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export default LocalAiSuitesSection;
