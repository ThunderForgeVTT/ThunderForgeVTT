import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { getAvailableActors } from "@/api/actorClaims";
import { removeMember } from "@/api/worldMembers";
import {
  GRANT_LABEL,
  clearDiscordRoleLimit,
  dismissDiscordRoleLoss,
  fetchDiscordGuildMembers,
  fetchDiscordInvites,
  fetchDiscordRoleLimits,
  revokeDiscordInvite,
  sendDiscordInvite,
  setDiscordRoleLimit,
  setDiscordRoleLossChoice,
  wholeLink,
  type DiscordGuildMember,
  type DiscordInviteSent,
  type DiscordRoleGrant,
  type DiscordRoleLimits,
  type DiscordRoleLossChoice,
} from "@/api/discordInvites";
import type { WorldActorRecord } from "@/types/actor";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

const LOSS_LABEL: Record<DiscordRoleLossChoice, string> = {
  TELL: "Tell me, and let me remove them",
  REMOVE: "Remove them (their character stays, unclaimed)",
  NOTHING: "Nothing",
};

const STATE_LABEL: Record<DiscordInviteSent["state"], string> = {
  sent: "sent",
  undeliverable: "not delivered: pass the link on another way",
  used: "used",
  revoked: "withdrawn",
  expired: "expired",
};

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * Spec 123 US4 and US5 (FR-036 to FR-043), on a registered world's Discord
 * card: what happens when a member loses the role they joined through, the
 * roles that limit who may be invited, inviting a member of the server
 * (with an offered character), and the invites sent. Membership
 * administration: done here or in Discord, never by an assistant (FR-071),
 * except the role-loss choice.
 */
export function WorldDiscordMembership({
  worldId,
  roleLoss,
}: {
  worldId: string;
  /** The registration's choice, as stored (`tell`, `remove`, `nothing`). */
  roleLoss: string;
}) {
  const [error, setError] = useState<string | null>(null);
  const [limits, setLimits] = useState<DiscordRoleLimits | null>(null);
  const [invites, setInvites] = useState<DiscordInviteSent[]>([]);

  const load = useCallback(
    (isCurrent: () => boolean = () => true) =>
      Promise.all([
        fetchDiscordRoleLimits(worldId),
        fetchDiscordInvites(worldId),
      ]).then(
        ([found, sent]) => {
          if (!isCurrent()) return;
          setLimits(found);
          setInvites(sent);
          setError(null);
        },
        (e: unknown) => {
          if (isCurrent()) setError(message(e));
        },
      ),
    [worldId],
  );
  const reload = useCallback(() => void load(), [load]);

  useEffect(() => {
    let current = true;
    void load(() => current);
    return () => {
      current = false;
    };
  }, [load]);

  return (
    <div className="grid gap-5" data-testid="discord-membership">
      <RoleLossChoice worldId={worldId} initial={roleLoss} onError={setError} />
      <RoleLimits
        worldId={worldId}
        limits={limits}
        onLimits={setLimits}
        onError={setError}
      />
      <InviteForm worldId={worldId} onSent={reload} onError={setError} />
      <InvitesSent
        worldId={worldId}
        invites={invites}
        limits={limits}
        onChanged={reload}
        onError={setError}
      />
      {error ? (
        <p
          role="alert"
          className="text-sm text-destructive"
          data-testid="discord-membership-error"
        >
          {error}
        </p>
      ) : null}
    </div>
  );
}

function RoleLossChoice({
  worldId,
  initial,
  onError,
}: {
  worldId: string;
  initial: string;
  onError: (e: string | null) => void;
}) {
  const [choice, setChoice] = useState<DiscordRoleLossChoice>(
    initial.toUpperCase() as DiscordRoleLossChoice,
  );
  const [saved, setSaved] = useState(false);
  return (
    <div className="grid gap-1">
      <Label htmlFor="discord-role-loss">
        When someone loses the Discord role they joined through
      </Label>
      <select
        id="discord-role-loss"
        data-testid="discord-role-loss"
        className="min-h-11 max-w-md rounded-md border bg-background px-3"
        value={choice}
        onChange={(e) => {
          const next = e.target.value as DiscordRoleLossChoice;
          setChoice(next);
          setSaved(false);
          setDiscordRoleLossChoice(worldId, next)
            .then(() => {
              setSaved(true);
              onError(null);
            })
            .catch((err: unknown) => onError(message(err)));
        }}
      >
        {(Object.keys(LOSS_LABEL) as DiscordRoleLossChoice[]).map((c) => (
          <option key={c} value={c}>
            {LOSS_LABEL[c]}
          </option>
        ))}
      </select>
      <p className="text-xs text-muted-foreground">
        A Game Master is never removed by a Discord role change.
        {saved ? (
          <span data-testid="discord-role-loss-saved"> Saved.</span>
        ) : null}
      </p>
    </div>
  );
}

function RoleLimits({
  worldId,
  limits,
  onLimits,
  onError,
}: {
  worldId: string;
  limits: DiscordRoleLimits | null;
  onLimits: (l: DiscordRoleLimits) => void;
  onError: (e: string | null) => void;
}) {
  const [roleId, setRoleId] = useState("");
  const [grants, setGrants] = useState<DiscordRoleGrant>("PLAYER");
  const [selfJoin, setSelfJoin] = useState(false);
  const [busy, setBusy] = useState(false);

  const act = async (fn: () => Promise<DiscordRoleLimits>) => {
    setBusy(true);
    try {
      onLimits(await fn());
      onError(null);
      setRoleId("");
      setSelfJoin(false);
    } catch (e) {
      onError(message(e));
    } finally {
      setBusy(false);
    }
  };

  const taken = new Set(limits?.limits.map((l) => l.roleId) ?? []);
  return (
    <section className="grid gap-2" data-testid="discord-role-limits">
      <h3 className="text-sm font-semibold">Who may be invited</h3>
      <p className="text-xs text-muted-foreground">
        {limits?.limits.length
          ? "Only holders of these Discord roles can be invited, each joining with the role shown."
          : "Anyone in the server can be invited. Choose roles to limit it to their holders."}{" "}
        No Discord role makes anyone a Game Master.
      </p>
      {limits?.limits.length ? (
        <ul className="grid gap-1">
          {limits.limits.map((l) => (
            <li
              key={l.roleId}
              className="flex flex-wrap items-center justify-between gap-2 rounded-md border p-2 text-sm"
              data-testid="discord-role-limit-row"
            >
              <span>
                <strong>@{l.roleName ?? l.roleId}</strong>
                {l.missing ? (
                  <span className="text-destructive">
                    {" "}
                    (missing from the server: nobody joins through it)
                  </span>
                ) : null}{" "}
                joins as {GRANT_LABEL[l.grants]}
                {l.selfJoin ? "; may join by themselves" : ""}
              </span>
              <Button
                variant="secondary"
                disabled={busy}
                onClick={() =>
                  void act(() => clearDiscordRoleLimit(worldId, l.roleId))
                }
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      <div className="flex flex-wrap items-end gap-2">
        <div className="grid gap-1">
          <Label htmlFor="discord-role-limit-role">Discord role</Label>
          <select
            id="discord-role-limit-role"
            data-testid="discord-role-limit-role"
            className="min-h-11 rounded-md border bg-background px-3"
            value={roleId}
            onChange={(e) => setRoleId(e.target.value)}
          >
            <option value="">Choose a role</option>
            {(limits?.roles ?? [])
              .filter((r) => !taken.has(r.id))
              .map((r) => (
                <option key={r.id} value={r.id}>
                  @{r.name}
                </option>
              ))}
          </select>
        </div>
        <div className="grid gap-1">
          <Label htmlFor="discord-role-limit-grants">Joins as</Label>
          <select
            id="discord-role-limit-grants"
            data-testid="discord-role-limit-grants"
            className="min-h-11 rounded-md border bg-background px-3"
            value={grants}
            onChange={(e) => setGrants(e.target.value as DiscordRoleGrant)}
          >
            <option value="PLAYER">Player</option>
            <option value="TRUSTED_PLAYER">Trusted Player</option>
          </select>
        </div>
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input
            type="checkbox"
            data-testid="discord-role-limit-self-join"
            checked={selfJoin}
            onChange={(e) => setSelfJoin(e.target.checked)}
          />
          May join by themselves (/thunderforge join)
        </label>
        <Button
          className="min-h-11"
          disabled={busy || roleId === ""}
          data-testid="discord-role-limit-add"
          onClick={() =>
            void act(() =>
              setDiscordRoleLimit(worldId, roleId, grants, selfJoin),
            )
          }
        >
          Add
        </Button>
      </div>
    </section>
  );
}

function InviteForm({
  worldId,
  onSent,
  onError,
}: {
  worldId: string;
  onSent: () => void;
  onError: (e: string | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [members, setMembers] = useState<DiscordGuildMember[]>([]);
  const [characters, setCharacters] = useState<WorldActorRecord[]>([]);
  const [member, setMember] = useState("");
  const [character, setCharacter] = useState("");
  const [trusted, setTrusted] = useState(false);
  const [busy, setBusy] = useState(false);
  const [link, setLink] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let live = true;
    const timer = window.setTimeout(() => {
      fetchDiscordGuildMembers(worldId, search.trim() || null)
        .then((found) => live && setMembers(found))
        .catch((e: unknown) => live && onError(message(e)));
    }, 200);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [open, search, worldId, onError]);

  useEffect(() => {
    if (!open) return;
    let live = true;
    getAvailableActors(worldId)
      .then((found) => live && setCharacters(found))
      .catch(() => live && setCharacters([]));
    return () => {
      live = false;
    };
  }, [open, worldId]);

  if (!open) {
    return (
      <div>
        <Button
          className="min-h-11"
          icon="worlds"
          data-testid="discord-invite-open"
          onClick={() => setOpen(true)}
        >
          Invite through Discord
        </Button>
      </div>
    );
  }

  const send = async () => {
    setBusy(true);
    try {
      const sent = await sendDiscordInvite({
        worldId,
        discordUserId: member,
        offeredActorId: character || null,
        trusted,
        expiresInHours: null,
      });
      setLink(wholeLink(sent.link));
      setMember("");
      setCharacter("");
      setTrusted(false);
      onError(null);
      onSent();
    } catch (e) {
      onError(message(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section
      className="grid gap-2 rounded-md border p-3"
      data-testid="discord-invite-form"
    >
      <h3 className="text-sm font-semibold">Invite through Discord</h3>
      <p className="text-xs text-muted-foreground">
        They get a direct message from the companion with a button that is
        theirs alone. It lasts seven days and works once.
      </p>
      <div className="grid gap-1">
        <Label htmlFor="discord-invite-search">Find a member</Label>
        <Input
          id="discord-invite-search"
          className="max-w-xs"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
      </div>
      <div className="grid gap-1">
        <Label htmlFor="discord-invite-member">Member</Label>
        <select
          id="discord-invite-member"
          data-testid="discord-invite-member"
          className="min-h-11 max-w-xs rounded-md border bg-background px-3"
          value={member}
          onChange={(e) => setMember(e.target.value)}
        >
          <option value="">Choose a member</option>
          {members.map((m) => (
            <option
              key={m.discordUserId}
              value={m.discordUserId}
              disabled={m.inWorld}
            >
              {m.displayName}
              {m.inWorld ? " (already in the world)" : ""}
            </option>
          ))}
        </select>
      </div>
      <div className="grid gap-1">
        <Label htmlFor="discord-invite-character">
          Offer a character (optional)
        </Label>
        <select
          id="discord-invite-character"
          data-testid="discord-invite-character"
          className="min-h-11 max-w-xs rounded-md border bg-background px-3"
          value={character}
          onChange={(e) => setCharacter(e.target.value)}
        >
          <option value="">None</option>
          {characters.map((c) => (
            <option key={c.id} value={c.id}>
              {c.label}
            </option>
          ))}
        </select>
        <p className="text-xs text-muted-foreground">
          Only characters open for claiming. Offering one does not reserve it.
        </p>
      </div>
      <label className="flex min-h-11 items-center gap-2 text-sm">
        <input
          type="checkbox"
          data-testid="discord-invite-trusted"
          checked={trusted}
          onChange={(e) => setTrusted(e.target.checked)}
        />
        Join as Trusted Player
      </label>
      <div className="flex flex-wrap gap-2">
        <Button
          className="min-h-11"
          disabled={busy || member === ""}
          data-testid="discord-invite-send"
          onClick={() => void send()}
        >
          Send invite
        </Button>
        <Button
          variant="secondary"
          className="min-h-11"
          onClick={() => setOpen(false)}
        >
          Close
        </Button>
      </div>
      {link ? (
        <div className="grid gap-1" data-testid="discord-invite-sent-link">
          <Label htmlFor="discord-invite-link">
            If the message does not arrive, pass on this link (shown once)
          </Label>
          <Input
            id="discord-invite-link"
            data-testid="discord-invite-link"
            readOnly
            value={link}
            onFocus={(e) => e.currentTarget.select()}
          />
        </div>
      ) : null}
    </section>
  );
}

function InvitesSent({
  worldId,
  invites,
  limits,
  onChanged,
  onError,
}: {
  worldId: string;
  invites: DiscordInviteSent[];
  limits: DiscordRoleLimits | null;
  onChanged: () => void;
  onError: (e: string | null) => void;
}) {
  const [busy, setBusy] = useState(false);
  const act = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
      onError(null);
      onChanged();
    } catch (e) {
      onError(message(e));
    } finally {
      setBusy(false);
    }
  };
  const roleName = (id: string | null) =>
    id ? (limits?.roles.find((r) => r.id === id)?.name ?? id) : null;
  const lost = invites.filter(
    (i) => i.roleLoss === "told" && i.stillMember && i.usedByUserId,
  );

  return (
    <section className="grid gap-2" data-testid="discord-invites-sent">
      {lost.length ? (
        <div className="grid gap-1" data-testid="discord-role-losses">
          <h3 className="text-sm font-semibold">Lost their Discord role</h3>
          <ul className="grid gap-1">
            {lost.map((i) => (
              <li
                key={i.id}
                role="status"
                className="flex flex-wrap items-center justify-between gap-2 rounded-md border p-2 text-sm"
                data-testid="discord-role-loss-row"
              >
                <span>
                  {i.usedBy ?? i.memberName ?? i.discordUserId} no longer holds
                  @{roleName(i.viaRoleId)}
                  {i.roleLostAt
                    ? ` (since ${dateTime.format(new Date(i.roleLostAt))})`
                    : ""}
                  .
                </span>
                <span className="flex gap-2">
                  <Button
                    variant="secondary"
                    disabled={busy}
                    data-testid="discord-role-loss-remove"
                    onClick={() =>
                      void act(() => removeMember(worldId, i.usedByUserId!))
                    }
                  >
                    Remove from the world
                  </Button>
                  <Button
                    variant="ghost"
                    disabled={busy}
                    onClick={() => void act(() => dismissDiscordRoleLoss(i.id))}
                  >
                    Keep them
                  </Button>
                </span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <h3 className="text-sm font-semibold">Invites sent</h3>
      {invites.length === 0 ? (
        <p className="text-sm text-muted-foreground">None yet.</p>
      ) : (
        <ul className="grid gap-1">
          {invites.map((i) => (
            <li
              key={i.id}
              className="flex flex-wrap items-center justify-between gap-2 rounded-md border p-2 text-sm"
              data-testid="discord-invite-row"
              data-state={i.state}
            >
              <span className="[overflow-wrap:anywhere]">
                <strong>{i.memberName ?? i.discordUserId}</strong>
                {i.offeredActorName ? `, offered ${i.offeredActorName}` : ""},
                as {GRANT_LABEL[i.role]}: {STATE_LABEL[i.state]}
                {i.state === "used" && i.usedBy ? ` by ${i.usedBy}` : ""}
                {i.state === "sent" || i.state === "undeliverable"
                  ? ` (until ${dateTime.format(new Date(i.expiresAt))})`
                  : ""}
              </span>
              {i.state === "sent" || i.state === "undeliverable" ? (
                <Button
                  variant="secondary"
                  disabled={busy}
                  onClick={() => void act(() => revokeDiscordInvite(i.id))}
                >
                  Withdraw
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

export default WorldDiscordMembership;
