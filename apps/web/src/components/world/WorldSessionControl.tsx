import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  endWorldSession,
  getWorldSession,
  startWorldSession,
  type WorldSession,
} from "@/api/worldSession";

/**
 * Spec 123 (research D7): the Game Master starts and ends a session by
 * hand. Each is a world event, and a registered world's Discord channel
 * hears of it when it chose sessions. Read on arrival and when the window
 * regains focus, as the play-pause banner is.
 */
export function WorldSessionControl({ worldId }: { worldId: string }) {
  const [session, setSession] = useState<WorldSession | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const read = useCallback(() => {
    getWorldSession(worldId)
      .then(setSession)
      .catch(() => undefined);
  }, [worldId]);

  useEffect(() => {
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, [read]);

  if (!session) return null;

  const change = async () => {
    setBusy(true);
    setError(null);
    try {
      setSession(
        await (session.inProgress ? endWorldSession : startWorldSession)(
          worldId,
        ),
      );
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Failed to change the session",
      );
      read();
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        variant="secondary"
        icon={session.inProgress ? "moon" : "torch"}
        data-testid="world-session-toggle"
        data-in-progress={session.inProgress ? "true" : "false"}
        onClick={() => void change()}
        disabled={busy}
      >
        {session.inProgress ? "End session" : "Start session"}
      </Button>
      {error ? (
        <span
          role="alert"
          className="text-sm text-danger"
          data-testid="world-session-error"
        >
          {error}
        </span>
      ) : null}
    </>
  );
}
