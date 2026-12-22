import { useCallback, useEffect, useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import {
  fetchDiscordCompanion,
  type DiscordCompanionStatus,
} from "@/api/discord";
import { SectionSettings } from "./SectionSettings";

/** How to run the companion, and what the GM, players and server admins do. */
export const GUIDE_URL =
  "https://github.com/ThunderForgeVTT/ThunderForgeVTT/blob/main/docs/guides/discord-companion.md";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/** The companion's fixed reasons, in the operator's words. */
const REASONS: Record<string, string> = {
  credentials_refused: "Discord refused the bot token.",
  intents_refused:
    "Discord refused the Server Members intent: switch it on in the Developer Portal.",
  missing_permissions: "The companion lacks a permission it needs there.",
  rate_limited: "Discord is rate limiting the companion.",
  discord_unreachable: "Discord could not be reached.",
};

/**
 * Spec 123 US1 (FR-004): the companion's card. Connected or offline since
 * when; its Discord application's name; the servers that installed it; the
 * last error per scope by fixed reason, never a credential. Below it, the
 * Discord application members link their accounts with.
 */
export function DiscordSection() {
  const [status, setStatus] = useState<DiscordCompanionStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setStatus(await fetchDiscordCompanion());
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    fetchDiscordCompanion()
      .then((found) => live && setStatus(found))
      .catch(
        (e: unknown) =>
          live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, []);

  return (
    <div className="grid gap-4">
      <Card
        surface="stone"
        className="grid gap-3 p-6"
        data-testid="admin-discord-companion"
      >
        {status === null ? (
          error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : (
            <p className="text-muted-foreground">Loading…</p>
          )
        ) : (
          <>
            <div className="flex flex-wrap items-center gap-3">
              <StatusBadge variant={status.connected ? "success" : "warning"}>
                {status.connected ? "Connected" : "Offline"}
              </StatusBadge>
              <span className="text-sm" data-testid="admin-discord-summary">
                {status.connected
                  ? `${status.applicationName ?? "The companion"} is in ${status.serverCount} Discord ${status.serverCount === 1 ? "server" : "servers"}.`
                  : status.offlineSince
                    ? `Offline since ${dateTime.format(new Date(status.offlineSince))}.`
                    : "The companion has never connected."}
              </span>
              <Button
                variant="secondary"
                className="min-h-11"
                onClick={() => void load()}
              >
                Refresh
              </Button>
            </div>
            {status.servers.length > 0 ? (
              <ul className="grid gap-1 text-sm">
                {status.servers.map((server) => (
                  <li key={server.id} className="[overflow-wrap:anywhere]">
                    {server.name || server.id}
                  </li>
                ))}
              </ul>
            ) : null}
            {status.errors.length > 0 ? (
              <ul
                className="grid gap-1 text-sm"
                data-testid="admin-discord-errors"
              >
                {status.errors.map((e) => (
                  <li key={e.scope} className="text-destructive">
                    {e.scope === "companion"
                      ? "The companion"
                      : `Server or channel ${e.scope}`}
                    : {REASONS[e.reason] ?? e.reason}
                  </li>
                ))}
              </ul>
            ) : null}
            {status.installUrl ? (
              <p className="text-sm">
                <a
                  className="underline"
                  href={status.installUrl}
                  target="_blank"
                  rel="noreferrer"
                >
                  Discord's install screen for the companion
                </a>
              </p>
            ) : null}
            {!status.linkConfigured ? (
              <p
                className="text-sm"
                data-testid="admin-discord-link-unconfigured"
              >
                Members cannot link Discord until the client id and secret below
                are set.
              </p>
            ) : null}
          </>
        )}
        <p className="text-sm">
          <a
            className="underline"
            href={GUIDE_URL}
            target="_blank"
            rel="noreferrer"
            data-testid="admin-discord-guide"
          >
            Setting up the Discord companion
          </a>
        </p>
      </Card>
      <Card surface="parchment" className="grid gap-4 p-6">
        <SectionSettings
          section="discord"
          except={["feature.discord_companion"]}
        />
      </Card>
    </div>
  );
}
