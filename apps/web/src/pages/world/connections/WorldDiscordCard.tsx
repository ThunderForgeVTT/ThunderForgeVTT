import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import {
  fetchWorldDiscordConnection,
  isDiscordId,
  registerDiscordServer,
  unregisterDiscordServer,
  type DiscordServer,
  type WorldDiscordConnection,
} from "@/api/discord";
import { connectionsHref } from "@/pages/user/connections/kinds";
import { WorldDiscordMembership } from "@/pages/world/connections/WorldDiscordMembership";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/** FR-033: said wherever a channel is chosen and while one is in use. */
export const EVERYONE_SEES =
  "Everyone who can read the channel sees what ThunderForge posts there: rolls made in Discord, and the happenings you choose to post.";

const BROKEN: Record<string, string> = {
  channel_gone: "the channel was deleted",
  guild_gone: "the companion was removed from the server",
  missing_permissions: "the companion may no longer post in the channel",
};

/**
 * Spec 123 US2 and US3 (FR-030 to FR-035): where this world is registered in
 * Discord, for its Game Master. Enter a server's id; invite the companion if
 * it is not there yet; choose a channel; registered at once. The server
 * decides every step (membership, channel, closed registrations); this card
 * shows what it says.
 */
export function WorldDiscordCard({ worldId }: { worldId: string }) {
  const [view, setView] = useState<WorldDiscordConnection | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [serverId, setServerId] = useState("");
  const [channelId, setChannelId] = useState("");

  const load = useCallback(
    async (guildId: string | null) => {
      try {
        setView(await fetchWorldDiscordConnection(worldId, guildId));
        setError(null);
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [worldId],
  );

  useEffect(() => {
    let live = true;
    fetchWorldDiscordConnection(worldId, null)
      .then((found) => live && setView(found))
      .catch(
        (e: unknown) =>
          live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, [worldId]);

  const act = async (fn: () => Promise<WorldDiscordConnection>) => {
    setBusy(true);
    setError(null);
    try {
      setView(await fn());
      setChannelId("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (view === null) {
    return error ? (
      <p role="alert" className="text-sm text-destructive">
        {error}
      </p>
    ) : (
      <Loader label="Loading Discord" />
    );
  }

  const registration = view.registration;
  const asked = serverId.trim();
  const serverValid = isDiscordId(asked);

  return (
    <Card
      surface="stone"
      className="grid min-w-0 gap-4 p-4 sm:p-6"
      data-testid="world-discord"
    >
      {!view.companionConnected ? (
        <p role="status" className="text-sm" data-testid="discord-offline">
          The Discord companion is offline
          {view.companionOfflineSince
            ? ` since ${dateTime.format(new Date(view.companionOfflineSince))}`
            : ""}
          . Registering waits until it is back.
        </p>
      ) : null}

      {registration ? (
        <div className="grid gap-3" data-testid="discord-registration">
          <p className="text-sm [overflow-wrap:anywhere]">
            Registered in{" "}
            <strong>{registration.serverName ?? registration.guildId}</strong>,
            in{" "}
            <strong>
              #{registration.channelName ?? registration.channelId}
            </strong>
            , since {dateTime.format(new Date(registration.registeredAt))}
            {registration.registeredBy
              ? ` by ${registration.registeredBy}`
              : ""}
            .
          </p>
          {registration.broken ? (
            <p role="alert" className="text-sm text-destructive">
              Posting has stopped:{" "}
              {BROKEN[registration.brokenReason ?? ""] ??
                "Discord refused the companion"}
              .
            </p>
          ) : null}
          <p
            className="text-sm text-muted-foreground"
            data-testid="discord-everyone-sees"
          >
            {EVERYONE_SEES}
          </p>
          {/* Spec 123 US4, US5: role limits, the role-loss choice, invites. */}
          <WorldDiscordMembership
            worldId={worldId}
            roleLoss={registration.roleLoss}
          />
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
              className="min-h-11"
              disabled={busy}
              data-testid="discord-unregister"
              onClick={() => {
                if (
                  window.confirm(
                    "Unregister this world from its Discord server? The channel is told. Its choices are kept if you register it in the same server again.",
                  )
                ) {
                  void act(() => unregisterDiscordServer(worldId));
                }
              }}
            >
              Unregister
            </Button>
          </div>
        </div>
      ) : (
        <div className="grid gap-3">
          {view.lastUnregistered ? (
            <p className="text-sm" data-testid="discord-last-unregistered">
              {view.lastUnregistered.byServerAdministrator
                ? "The Discord server's administrators unregistered this world"
                : "This world was unregistered"}{" "}
              on {dateTime.format(new Date(view.lastUnregistered.at))}.
            </p>
          ) : null}
          {!view.linked ? (
            <p className="text-sm" data-testid="discord-not-linked">
              To register this world, first{" "}
              <Link
                className="underline"
                to={connectionsHref({ anchor: "discord" })}
              >
                link your Discord account
              </Link>
              .
            </p>
          ) : null}
          <div className="grid gap-1">
            <Label htmlFor="discord-server-id">Discord server id</Label>
            <p className="text-xs text-muted-foreground">
              In Discord, turn on Developer Mode, then right-click the server
              and choose Copy Server ID.
            </p>
            <div className="flex flex-wrap gap-2">
              <Input
                id="discord-server-id"
                data-testid="discord-server-id"
                inputMode="numeric"
                autoComplete="off"
                className="max-w-xs"
                value={serverId}
                aria-invalid={asked !== "" && !serverValid}
                onChange={(e) => setServerId(e.target.value)}
              />
              <Button
                variant="secondary"
                className="min-h-11"
                disabled={busy || !serverValid}
                data-testid="discord-server-check"
                onClick={() => void load(asked)}
              >
                Check
              </Button>
            </div>
            {asked !== "" && !serverValid ? (
              <p className="text-xs text-destructive">
                A server id is 17 to 20 digits.
              </p>
            ) : null}
          </div>
          {view.server ? (
            <ServerChoice
              server={view.server}
              channelId={channelId}
              busy={busy}
              onChannel={setChannelId}
              onCheckAgain={() => void load(view.server!.guildId)}
              onRegister={() =>
                void act(() =>
                  registerDiscordServer(
                    worldId,
                    view.server!.guildId,
                    channelId,
                  ),
                )
              }
            />
          ) : null}
        </div>
      )}

      {error ? (
        <p
          role="alert"
          className="text-sm text-destructive"
          data-testid="discord-error"
        >
          {error}
        </p>
      ) : null}
    </Card>
  );
}

function ServerChoice({
  server,
  channelId,
  busy,
  onChannel,
  onCheckAgain,
  onRegister,
}: {
  server: DiscordServer;
  channelId: string;
  busy: boolean;
  onChannel: (id: string) => void;
  onCheckAgain: () => void;
  onRegister: () => void;
}) {
  if (!server.installed) {
    return (
      <div className="grid gap-2" data-testid="discord-not-installed">
        <p className="text-sm">
          The ThunderForge companion is not in that server yet. Someone who can
          manage the server invites it; then check again.
        </p>
        <div className="flex flex-wrap gap-2">
          {server.installUrl ? (
            <Button asChild className="min-h-11">
              <a
                href={server.installUrl}
                target="_blank"
                rel="noreferrer"
                data-testid="discord-invite"
              >
                Invite to your server
              </a>
            </Button>
          ) : null}
          <Button
            variant="secondary"
            className="min-h-11"
            onClick={onCheckAgain}
          >
            Check again
          </Button>
        </div>
      </div>
    );
  }
  if (!server.youAreMember) {
    return (
      <p className="text-sm" data-testid="discord-not-member">
        Your linked Discord account is not a member of{" "}
        {server.name ?? "that server"}. Join it in Discord, then check again.
      </p>
    );
  }
  if (!server.registrationsOpen) {
    return (
      <p className="text-sm" data-testid="discord-closed">
        {server.name ?? "That server"}'s administrators have closed
        registrations.
      </p>
    );
  }
  return (
    <div className="grid gap-2" data-testid="discord-choose-channel">
      <Label htmlFor="discord-channel">
        Channel in {server.name ?? "the server"}
      </Label>
      <select
        id="discord-channel"
        data-testid="discord-channel"
        className="min-h-11 max-w-xs rounded-md border bg-background px-3"
        value={channelId}
        onChange={(e) => onChannel(e.target.value)}
      >
        <option value="">Choose a channel</option>
        {server.channels.map((c) => (
          <option key={c.id} value={c.id} disabled={c.taken}>
            #{c.name}
            {c.taken ? " (another world's)" : ""}
          </option>
        ))}
      </select>
      <p
        className="text-sm text-muted-foreground"
        data-testid="discord-everyone-sees"
      >
        {EVERYONE_SEES}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          className="min-h-11"
          disabled={busy || channelId === ""}
          data-testid="discord-register"
          onClick={onRegister}
        >
          Register
        </Button>
      </div>
    </div>
  );
}

export default WorldDiscordCard;
