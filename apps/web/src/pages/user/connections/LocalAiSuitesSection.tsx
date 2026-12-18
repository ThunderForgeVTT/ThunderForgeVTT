import { useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { useLocalAiKeys } from "@/hooks/useLocalAiKeys";
import { leaveOutLabel } from "@/components/images/promptGuidance";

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
 */
export function LocalAiSuitesSection() {
  const { keys, error, refetch, create, revoke } = useLocalAiKeys();
  const [name, setName] = useState("");
  const [secret, setSecret] = useState<string | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [making, setMaking] = useState(false);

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
        <h3 className="text-lg font-semibold">Connect a generator</h3>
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
            <h3 className="text-lg font-semibold [overflow-wrap:anywhere]">
              {key.name}
            </h3>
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
          </div>
          <Button
            variant="secondary"
            className="min-h-11 min-w-11"
            data-testid="local-ai-key-revoke"
            aria-label={`Disconnect ${key.name}`}
            onClick={() => void disconnect(key.id, key.name)}
          >
            Disconnect
          </Button>
        </Card>
      ))}
    </div>
  );
}

export default LocalAiSuitesSection;
