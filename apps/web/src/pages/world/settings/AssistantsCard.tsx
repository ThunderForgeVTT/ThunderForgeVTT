import { useEffect, useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Switch } from "@thunderforge/ui/switch.tsx";
import {
  getWorldAssistantCapabilities,
  setWorldAssistantCapabilities,
} from "@/api/assistants";
import type { WorldAssistantCapabilities } from "@/types/assistants";
import {
  CAPABILITY_LINES,
  isDisabled,
  withCapability,
  type CapabilityKey,
} from "./assistantCapabilities";

export interface AssistantsCardProps {
  worldId: string;
}

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/**
 * Spec 107 FR-027: what AI assistants may do in this world, decided by its
 * Owner and Game Masters. An assistant only ever helps a person at this
 * table; none of these lets one run the game.
 */
export function AssistantsCard({ worldId }: AssistantsCardProps) {
  const [caps, setCaps] = useState<WorldAssistantCapabilities | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    getWorldAssistantCapabilities(worldId)
      .then((c) => live && setCaps(c))
      .catch((e: unknown) => {
        if (live) setError(e instanceof Error ? e.message : String(e));
      });
    return () => {
      live = false;
    };
  }, [worldId]);

  const change = async (key: CapabilityKey, on: boolean) => {
    if (!caps) return;
    const next = withCapability(caps, key, on);
    setSaving(true);
    setError(null);
    try {
      setCaps(
        await setWorldAssistantCapabilities(worldId, {
          playersConnect: next.playersConnect,
          playersWrite: next.playersWrite,
          gameMastersConnect: next.gameMastersConnect,
          gmCharacterWrite: next.gmCharacterWrite,
        }),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card className="grid gap-4 p-6" data-testid="assistants-card">
      <div className="grid gap-1">
        <h4 className="text-lg font-semibold">AI assistants</h4>
        <p className="text-sm text-muted-foreground">
          What assistants that people at this table connect may do here. They
          act for one person, reach only what that person may, and anything they
          write is marked as written with an assistant&apos;s help.
        </p>
      </div>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      {caps && (
        <ul className="grid gap-4">
          {CAPABILITY_LINES.map((line) => {
            const id = `assistant-capability-${line.key}`;
            const disabled = saving || isDisabled(line.key, caps);
            return (
              <li key={line.key} className="flex items-start gap-3">
                <Switch
                  id={id}
                  data-testid={id}
                  checked={caps[line.key]}
                  disabled={disabled}
                  onCheckedChange={(on) => void change(line.key, on)}
                />
                <div className="grid gap-0.5">
                  <label htmlFor={id} className="font-medium">
                    {line.label}
                  </label>
                  <p className="text-sm text-muted-foreground">
                    {line.consequence}
                  </p>
                </div>
              </li>
            );
          })}
        </ul>
      )}
      {caps?.updatedBy && caps.updatedAt && (
        <p className="text-xs text-muted-foreground">
          Last changed by {caps.updatedBy.displayName},{" "}
          {dateTime.format(new Date(caps.updatedAt))}.
        </p>
      )}
    </Card>
  );
}
