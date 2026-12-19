import { DndBeyondExportSteps } from "@/pages/world/actor/import/DndBeyondExportSteps";
import { useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { useDndBeyondConnection } from "@/hooks/useDndBeyondConnection";
import type {
  DndBeyondConnection,
  DndBeyondSessionStatus,
} from "@/api/dndBeyond";
import {
  useReportConnection,
  type ConnectionStatus,
} from "./useReportConnection";

const GUIDE_URL =
  "https://github.com/mbround18/ThunderForgeVTT/blob/main/docs/guides/dndbeyond-import.md";

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

const USERNAME = /^[A-Za-z0-9_.-]{1,64}$/;

/**
 * US9 (FR-134, FR-135): no username is not set; a sign-in D&D Beyond
 * refused needs a new one (US9/AC3); otherwise connected.
 */
export function dndBeyondStatus(
  connection: DndBeyondConnection | null,
  error: string | null,
): ConnectionStatus | null {
  if (connection === null) {
    return error
      ? {
          state: "attention",
          summary: "Couldn't load your D&D Beyond connection.",
          action: { label: "Retry", target: "dndbeyond-retry" },
        }
      : null;
  }
  if (!connection.username) {
    return {
      state: "not_set",
      summary: "No username saved.",
      action: { label: "Add your username", target: "dndbeyond-username" },
    };
  }
  if (connection.session?.refusedAt) {
    return {
      state: "attention",
      summary: `${connection.username} · D&D Beyond refused the saved sign-in`,
      action: { label: "Replace the sign-in", target: "dndbeyond-session" },
    };
  }
  return {
    state: "connected",
    summary: connection.session
      ? `${connection.username} · sign-in saved`
      : connection.username,
    action: { label: "Change username", target: "dndbeyond-username" },
  };
}

/**
 * Spec 118 US3 and US8, as the D&D Beyond section of the Connections page:
 * the person's username (so a character link can be imported), and an
 * optional sign-in for characters that are not public.
 *
 * The sign-in is write-only: once saved, only when it was saved, used or
 * refused, and at most its last four characters, ever come back.
 */
export function DndBeyondSection() {
  const {
    connection,
    error,
    refetch,
    saveUsername,
    remove,
    saveSession,
    removeSession,
  } = useDndBeyondConnection();
  useReportConnection(dndBeyondStatus(connection, error));
  const [username, setUsername] = useState<string | null>(null);
  const [session, setSession] = useState("");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const shownName = username ?? connection?.username ?? "";

  const act = async (fn: () => Promise<void>) => {
    setRefusal(null);
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const disconnect = () => {
    if (
      !window.confirm(
        "Remove your D&D Beyond connection? Your username and any saved sign-in are deleted. Characters you imported stay as they are.",
      )
    ) {
      return;
    }
    void act(async () => {
      await remove();
      setUsername(null);
    });
  };

  if (connection === null) {
    return error ? (
      <div className="flex flex-wrap items-center gap-3">
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
        <Button
          id="dndbeyond-retry"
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
    <div className="grid min-w-0 gap-4" data-testid="dndbeyond-section">
      <p className="text-sm text-muted-foreground">
        ThunderForge downloads a character's sheet from D&amp;D Beyond only when
        you ask it to, and only that character. See the{" "}
        <a
          href={GUIDE_URL}
          className="underline"
          target="_blank"
          rel="noreferrer"
        >
          D&amp;D Beyond import guide
        </a>
        .
      </p>
      <DndBeyondExportSteps where="import" />

      <Card surface="stone" className="grid min-w-0 gap-3 p-4 sm:p-6">
        <h4 className="text-base font-semibold">Your username</h4>
        <div className="grid gap-1">
          <Label htmlFor="dndbeyond-username">D&amp;D Beyond username</Label>
          <Input
            id="dndbeyond-username"
            data-testid="dndbeyond-username"
            maxLength={64}
            autoComplete="off"
            value={shownName}
            onChange={(e) => setUsername(e.target.value)}
          />
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            className="min-h-11"
            disabled={
              busy ||
              !USERNAME.test(shownName.trim()) ||
              shownName.trim() === connection.username
            }
            data-testid="dndbeyond-username-save"
            onClick={() =>
              void act(async () => {
                await saveUsername(shownName.trim());
                setUsername(null);
              })
            }
          >
            Save
          </Button>
          {connection.username ? (
            <Button
              variant="secondary"
              className="min-h-11"
              disabled={busy}
              data-testid="dndbeyond-remove"
              onClick={disconnect}
            >
              Remove connection
            </Button>
          ) : null}
        </div>
      </Card>

      {connection.username ? (
        <SessionCard
          session={connection.session}
          canStore={connection.canStoreSession}
          value={session}
          busy={busy}
          onChange={setSession}
          onSave={() =>
            void act(async () => {
              await saveSession(session.trim());
              setSession("");
            })
          }
          onRemove={() => void act(removeSession)}
        />
      ) : null}

      {refusal ? (
        <p role="alert" className="text-sm text-destructive">
          {refusal}
        </p>
      ) : null}
    </div>
  );
}

function SessionCard({
  session,
  canStore,
  value,
  busy,
  onChange,
  onSave,
  onRemove,
}: {
  session: DndBeyondSessionStatus | null;
  canStore: boolean;
  value: string;
  busy: boolean;
  onChange: (v: string) => void;
  onSave: () => void;
  onRemove: () => void;
}) {
  return (
    <Card surface="stone" className="grid min-w-0 gap-3 p-4 sm:p-6">
      <h4 className="text-base font-semibold">Private characters (optional)</h4>
      <p
        className="text-sm text-muted-foreground"
        data-testid="dndbeyond-session-warning"
      >
        Public characters need nothing more. For a private one, paste your
        D&amp;D Beyond <code>CobaltSession</code> cookie. It is your full
        sign-in to D&amp;D Beyond: ThunderForge stores it encrypted, uses it
        only to download a sheet you asked for, and never shows it again. It
        expires when D&amp;D Beyond signs you out; remove it here at any time.
      </p>
      {session ? (
        <p
          className="text-sm [overflow-wrap:anywhere]"
          data-testid="dndbeyond-session-status"
        >
          Saved {dateTime.format(new Date(session.savedAt))} ·{" "}
          <code>{session.hint}</code>
          {session.lastUsedAt
            ? ` · last used ${dateTime.format(new Date(session.lastUsedAt))}`
            : " · not used yet"}
          {session.refusedAt ? (
            <span className="text-destructive">
              {` · refused ${dateTime.format(new Date(session.refusedAt))}: sign in again and update it`}
            </span>
          ) : null}
        </p>
      ) : null}
      {canStore ? (
        <>
          <div className="grid gap-1">
            <Label htmlFor="dndbeyond-session">
              {session ? "Replace the sign-in" : "CobaltSession cookie"}
            </Label>
            <Input
              id="dndbeyond-session"
              data-testid="dndbeyond-session"
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={value}
              onChange={(e) => onChange(e.target.value)}
            />
          </div>
          <div className="flex flex-wrap gap-2">
            <Button
              className="min-h-11"
              disabled={busy || value.trim() === ""}
              data-testid="dndbeyond-session-save"
              onClick={onSave}
            >
              Save sign-in
            </Button>
            {session ? (
              <Button
                variant="secondary"
                className="min-h-11"
                disabled={busy}
                data-testid="dndbeyond-session-remove"
                onClick={onRemove}
              >
                Remove sign-in
              </Button>
            ) : null}
          </div>
        </>
      ) : (
        <p
          className="text-sm text-muted-foreground"
          data-testid="dndbeyond-session-unavailable"
        >
          This server cannot store D&amp;D Beyond sign-ins: its administrator
          has not set a master key. Public characters still import.
        </p>
      )}
    </Card>
  );
}

export default DndBeyondSection;
