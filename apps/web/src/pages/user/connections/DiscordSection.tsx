import { useCallback, useEffect, useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  DISCORD_LINK_START,
  fetchMyDiscordLink,
  linkResultMessage,
  unlinkDiscord,
  type DiscordLink,
} from "@/api/discord";
import {
  useReportConnection,
  type ConnectionStatus,
} from "./useReportConnection";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/** US6: linked, or not yet; a failed load needs attention. */
export function discordStatus(
  link: DiscordLink | null | undefined,
  error: string | null,
): ConnectionStatus | null {
  if (link === undefined) {
    return error
      ? {
          state: "attention",
          summary: "Couldn't load your Discord link.",
          action: { label: "Retry", target: "discord-retry" },
        }
      : null;
  }
  if (link === null) {
    return {
      state: "not_set",
      summary: "Not linked.",
      action: { label: "Link Discord", target: "discord-link" },
    };
  }
  return {
    state: "connected",
    summary: link.displayName || link.discordUserId,
    action: { label: "Unlink", target: "discord-unlink" },
  };
}

/**
 * Spec 123 US6 (FR-020 to FR-022): the person's Discord account, linked
 * through Discord's own consent screen, so the companion can act for them in
 * Discord servers: rolling as their character, joining worlds, registering
 * worlds they run. Only the account's id and name are kept.
 */
export function DiscordSection() {
  const [link, setLink] = useState<DiscordLink | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [result] = useState(() =>
    linkResultMessage(
      new URLSearchParams(window.location.search).get("discord"),
    ),
  );

  const refetch = useCallback(async () => {
    try {
      setLink(await fetchMyDiscordLink());
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    fetchMyDiscordLink()
      .then((found) => live && setLink(found))
      .catch(
        (e: unknown) =>
          live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, []);

  useReportConnection(discordStatus(link, error));

  const unlink = async () => {
    if (
      !window.confirm(
        "Unlink your Discord account? The Discord companion stops acting for you at once. Nothing you did through it is undone.",
      )
    ) {
      return;
    }
    setBusy(true);
    try {
      await unlinkDiscord();
      await refetch();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (link === undefined) {
    return error ? (
      <div className="flex flex-wrap items-center gap-3">
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
        <Button
          id="discord-retry"
          variant="secondary"
          className="min-h-11"
          onClick={() => void refetch()}
        >
          Retry
        </Button>
      </div>
    ) : (
      <p className="text-muted-foreground">Loading…</p>
    );
  }

  return (
    <div className="grid min-w-0 gap-4" data-testid="discord-section">
      {result ? (
        <p role="status" className="text-sm" data-testid="discord-link-result">
          {result}
        </p>
      ) : null}
      <Card surface="stone" className="grid min-w-0 gap-3 p-4 sm:p-6">
        {link ? (
          <>
            <p
              className="text-sm [overflow-wrap:anywhere]"
              data-testid="discord-linked"
            >
              Linked to{" "}
              <strong>{link.displayName || link.discordUserId}</strong> since{" "}
              {dateTime.format(new Date(link.linkedAt))}.
            </p>
            <div className="flex flex-wrap gap-2">
              <Button
                id="discord-unlink"
                variant="secondary"
                className="min-h-11"
                disabled={busy}
                data-testid="discord-unlink"
                onClick={() => void unlink()}
              >
                Unlink
              </Button>
            </div>
          </>
        ) : (
          <>
            <p className="text-sm text-muted-foreground">
              Linking opens Discord, which asks you to let ThunderForge know who
              you are there. ThunderForge keeps your Discord account's id and
              name, nothing else.
            </p>
            <div className="flex flex-wrap gap-2">
              <Button asChild className="min-h-11">
                <a
                  id="discord-link"
                  href={DISCORD_LINK_START}
                  data-testid="discord-link"
                >
                  Link Discord
                </a>
              </Button>
            </div>
          </>
        )}
      </Card>
    </div>
  );
}

export default DiscordSection;
