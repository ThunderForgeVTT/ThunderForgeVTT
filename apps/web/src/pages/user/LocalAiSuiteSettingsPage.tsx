import { useState } from "react";
import { SEO } from "@/components/seo/SEO";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { FEATURE_IMAGE_GENERATION } from "@/api/featureFlags";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { useLocalAiKeys } from "@/hooks/useLocalAiKeys";
import type { SeoConfig } from "@/types/seo";

export const localAiSuiteSettingsPageSeo: SeoConfig = {
  title: "Local AI suite",
  description:
    "Connect ThunderForge's local AI suite, which makes pictures on your own graphics card.",
  canonicalPath: "/settings/local-ai",
  noindex: true,
};

const GUIDE_URL =
  "https://github.com/mbround18/ThunderForgeVTT/blob/main/docs/guides/local-ai-suite.md";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/**
 * Spec 112 US4: connect a generator (a worker key, shown once), see which
 * are connected, revoke one. Generating happens on the person's own
 * machine; nothing here runs a model.
 */
export function LocalAiSuiteSettingsPage() {
  const flagOn = useFeatureFlag(FEATURE_IMAGE_GENERATION);
  const { keys, error, create, revoke } = useLocalAiKeys();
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
    await revoke(id);
  };

  return (
    <>
      <SEO {...localAiSuiteSettingsPageSeo} />
      <Container>
        <main className="grid gap-6 py-8">
          <header className="grid gap-1">
            <h1 className="text-2xl font-semibold">Local AI suite</h1>
            <p className="text-sm text-muted-foreground">
              ThunderForge's local AI suite makes pictures for your characters,
              lore and scenes on your own graphics card. It connects to this
              instance with a key you make here; nothing is generated on the
              server. See the{" "}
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
          </header>

          {flagOn ? (
            <Card surface="stone" className="grid gap-3 p-6">
              <h2 className="text-lg font-semibold">Connect a generator</h2>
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
                className="justify-self-start"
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
                <div className="grid gap-2" data-testid="local-ai-key-secret">
                  <p className="text-sm">
                    Put this key in the suite's <code>.env</code> as{" "}
                    <code>THUNDERFORGE_LOCAL_AI_KEY</code>. It is shown only
                    now.
                  </p>
                  <code
                    className="break-all rounded bg-secondary p-2 text-sm"
                    data-testid="local-ai-key-secret-value"
                  >
                    {secret}
                  </code>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="justify-self-start"
                    onClick={() => void navigator.clipboard?.writeText(secret)}
                  >
                    Copy
                  </Button>
                </div>
              ) : null}
            </Card>
          ) : (
            <p
              className="text-sm text-muted-foreground"
              data-testid="local-ai-off"
            >
              Image generation is switched off on this instance.
            </p>
          )}

          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
          {keys === null && !error ? (
            <p className="text-muted-foreground">Loading…</p>
          ) : null}
          {keys?.length === 0 ? (
            <p className="text-muted-foreground" data-testid="local-ai-none">
              No generator is connected.
            </p>
          ) : null}
          {keys?.map((key) => (
            <Card
              key={key.id}
              surface="stone"
              className="flex flex-wrap items-start justify-between gap-3 p-6"
              data-testid="local-ai-key"
              data-connected={key.connected ? "true" : "false"}
            >
              <div className="grid gap-1">
                <h2 className="text-lg font-semibold">{key.name}</h2>
                <p
                  className="text-sm text-muted-foreground"
                  data-testid="local-ai-key-state"
                >
                  {key.connected ? "Connected" : "Not connected"}
                  {key.reportedModelLabel ? ` · ${key.reportedModelLabel}` : ""}
                  {key.lastSeenAt
                    ? ` · last seen ${dateTime.format(new Date(key.lastSeenAt))}`
                    : " · never seen"}
                </p>
              </div>
              <Button
                variant="secondary"
                data-testid="local-ai-key-revoke"
                onClick={() => void disconnect(key.id, key.name)}
              >
                Disconnect
              </Button>
            </Card>
          ))}
        </main>
      </Container>
    </>
  );
}

export default LocalAiSuiteSettingsPage;
