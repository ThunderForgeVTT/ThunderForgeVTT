import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { getWorldActors } from "@/api/actors";
import {
  getLoreSecrets,
  getMyLoreNote,
  revealLoreSecret,
  setMyLoreNote,
} from "@/api/lore";
import { withdrawReveal } from "@/api/reveals";
import type { WorldActorRecord } from "@/types/actor";
import type { LoreSecretsRecord } from "@/types/lore";

/**
 * Spec 108 (US4): each secret of an entry, who has been shown it, and the
 * record of showing and taking back. The Game Master's alone.
 */
export function LoreSecretsPanel({
  worldId,
  loreEntryId,
  refreshKey,
}: {
  worldId: string;
  loreEntryId: string;
  /** Changes when the entry is saved, so new secrets are listed. */
  refreshKey: string;
}) {
  const [record, setRecord] = useState<LoreSecretsRecord | null>(null);
  const [characters, setCharacters] = useState<WorldActorRecord[]>([]);
  const [chosen, setChosen] = useState<Record<string, string[]>>({});
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    getLoreSecrets(loreEntryId)
      .then(setRecord)
      .catch(() => setRecord(null));
  }, [loreEntryId]);
  useEffect(load, [load, refreshKey]);
  useEffect(() => {
    let live = true;
    getWorldActors(worldId)
      .then((rows) => live && setCharacters(rows.filter((a) => !a.isNpc)))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [worldId]);

  const run = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
      load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!record || record.secrets.length === 0) return null;
  return (
    <Card className="grid gap-4 p-4" data-testid="lore-secrets">
      <div>
        <h2 className="font-semibold">Secrets in this entry</h2>
        <p className="text-sm text-muted-foreground">
          Players see a secret only once you show it to them.
        </p>
      </div>
      {record.secrets.map((secret) => {
        const toParty = secret.reveals.some((r) => r.toActorId === null);
        const picks = chosen[secret.key] ?? [];
        return (
          <section
            key={secret.key}
            className="grid gap-2 rounded-lg border p-3"
            data-testid={`lore-secret-${secret.key}`}
          >
            <p className="text-sm italic">“{secret.excerpt}”</p>
            <p className="text-sm text-muted-foreground">
              {secret.reveals.length === 0
                ? "Shown to no one."
                : toParty
                  ? "Shown to the whole party."
                  : "Shown to some characters."}
            </p>
            {secret.reveals.length > 0 ? (
              <ul className="flex flex-wrap gap-2">
                {secret.reveals.map((r) => (
                  <li
                    key={r.id}
                    className="flex items-center gap-1 rounded-full border px-3 py-0.5 text-sm"
                  >
                    <span>{r.toActorLabel ?? "The party"}</span>
                    <button
                      type="button"
                      aria-label={`Take back from ${r.toActorLabel ?? "the party"}`}
                      className="text-muted-foreground hover:text-foreground"
                      disabled={busy}
                      onClick={() => void run(() => withdrawReveal(r.id))}
                    >
                      ×
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
            <div className="flex flex-wrap items-center gap-2">
              {!toParty ? (
                <Button
                  size="sm"
                  disabled={busy}
                  data-testid="lore-secret-show-all"
                  onClick={() =>
                    void run(() =>
                      revealLoreSecret(loreEntryId, secret.key, []),
                    )
                  }
                >
                  Show the party
                </Button>
              ) : null}
              {characters.length > 0 ? (
                <>
                  <select
                    multiple
                    aria-label="Characters to show"
                    className="min-h-8 rounded-lg border border-input bg-transparent px-2 text-sm"
                    value={picks}
                    data-testid="lore-secret-characters"
                    onChange={(e) =>
                      setChosen({
                        ...chosen,
                        [secret.key]: Array.from(e.target.selectedOptions).map(
                          (o) => o.value,
                        ),
                      })
                    }
                  >
                    {characters.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.label}
                      </option>
                    ))}
                  </select>
                  <Button
                    size="sm"
                    variant="secondary"
                    disabled={busy || picks.length === 0}
                    data-testid="lore-secret-show-chosen"
                    onClick={() =>
                      void run(() =>
                        revealLoreSecret(loreEntryId, secret.key, picks),
                      )
                    }
                  >
                    Show them
                  </Button>
                </>
              ) : null}
            </div>
          </section>
        );
      })}
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      {record.log.length > 0 ? (
        <details className="text-sm" data-testid="lore-secret-log">
          <summary className="cursor-pointer font-medium">Record</summary>
          <ol className="mt-2 grid gap-1 text-muted-foreground">
            {record.log.map((line, i) => (
              <li key={`${line.at}-${i}`}>
                {new Date(line.at).toLocaleString()} —{" "}
                {line.action === "reveal" ? "shown to" : "taken back from"}{" "}
                {line.toActorLabel ?? "the party"}
              </li>
            ))}
          </ol>
        </details>
      ) : null}
    </Card>
  );
}

/** Spec 108 (FR-029): a player's own note on an entry, seen by no one else. */
export function LoreNote({ loreEntryId }: { loreEntryId: string }) {
  const [body, setBody] = useState<string | null>(null);
  const [saved, setSaved] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    getMyLoreNote(loreEntryId)
      .then((note) => {
        if (!live) return;
        setBody(note?.body ?? "");
        setSaved(note?.body ?? "");
      })
      .catch(() => live && setBody(""));
    return () => {
      live = false;
    };
  }, [loreEntryId]);
  if (body === null) return null;
  return (
    <Card className="grid gap-2 p-4" data-testid="lore-note">
      <h2 className="font-semibold">My notes</h2>
      <p className="text-sm text-muted-foreground">Only you see these.</p>
      <textarea
        className="min-h-24 rounded-lg border border-input bg-transparent p-2 text-sm"
        value={body}
        maxLength={20000}
        aria-label="My notes on this entry"
        data-testid="lore-note-body"
        onChange={(e) => setBody(e.target.value)}
        onBlur={async () => {
          if (body === saved) return;
          try {
            await setMyLoreNote(loreEntryId, body);
            setSaved(body);
            setStatus("Saved.");
          } catch (e) {
            setStatus(e instanceof Error ? e.message : "Could not save.");
          }
        }}
      />
      {status ? (
        <span role="status" className="text-sm text-muted-foreground">
          {status}
        </span>
      ) : null}
    </Card>
  );
}
