import { useEffect, useState } from "react";
import { Link, useLocation } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import {
  createSessionRecap,
  deleteSessionRecap,
  getWorldSessionRecaps,
  updateSessionRecap,
} from "@/api/lore";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import type { SessionRecapRecord } from "@/types/lore";
import { LoreMarkdownRenderer } from "./LoreMarkdownRenderer";

/** The fragment a recap is reached by, from an entry's "last came up in". */
export const recapAnchor = (number: number) => `session-${number}`;

function playedOnLabel(day: string | null): string | null {
  if (!day) return null;
  const date = new Date(`${day}T00:00:00`);
  return Number.isNaN(date.getTime())
    ? null
    : date.toLocaleDateString(undefined, { dateStyle: "medium" });
}

/**
 * Spec 108 (FR-033): each session's recap, the latest first. The Game
 * Master writes them; every member reads them, a link shown only where
 * they may see its target.
 */
export default function LoreRecapsPage() {
  const { world, isGm } = useWorldFrame();
  const worldId = world.id;
  const location = useLocation();
  const [recaps, setRecaps] = useState<SessionRecapRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);

  useEffect(() => {
    let live = true;
    getWorldSessionRecaps(worldId)
      .then((rows) => live && setRecaps(rows))
      .catch(
        (e) => live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, [worldId]);

  // Arriving from an entry: bring its session into view.
  useEffect(() => {
    if (!recaps || !location.hash) return;
    document
      .getElementById(location.hash.slice(1))
      ?.scrollIntoView({ block: "start" });
  }, [recaps, location.hash]);

  const replace = (recap: SessionRecapRecord) =>
    setRecaps((rows) =>
      (rows ?? []).map((r) => (r.id === recap.id ? recap : r)),
    );

  return (
    <div
      className="mx-auto grid w-full max-w-3xl gap-6 p-4 sm:p-6"
      data-testid="lore-recaps"
    >
      <header className="grid gap-1">
        <Link
          to={`/world/${worldId}/lore`}
          className="text-sm text-muted-foreground hover:text-foreground hover:underline"
        >
          ← Lore
        </Link>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold">Session recaps</h1>
          {isGm && !writing ? (
            <Button
              onClick={() => setWriting(true)}
              data-testid="lore-recap-new"
            >
              Write the next recap
            </Button>
          ) : null}
        </div>
        <p className="text-sm text-muted-foreground">
          What happened, session by session. Every lore entry a recap links
          shows the last session it came up in.
        </p>
      </header>

      {isGm && writing ? (
        <RecapForm
          heading={`Session ${(recaps?.[0]?.number ?? 0) + 1}`}
          submitLabel="Add the recap"
          onCancel={() => setWriting(false)}
          onSubmit={async (draft) => {
            const made = await createSessionRecap(worldId, draft);
            setRecaps((rows) => [made, ...(rows ?? [])]);
            setWriting(false);
          }}
        />
      ) : null}

      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : !recaps ? (
        <Loader label="Loading recaps" />
      ) : recaps.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {isGm
            ? "No recaps yet. Write one after the session, linking the lore that came up."
            : "No recaps yet."}
        </p>
      ) : (
        <ol className="grid gap-4">
          {recaps.map((recap) => (
            <RecapItem
              key={recap.id}
              recap={recap}
              worldId={worldId}
              isGm={isGm}
              onSaved={replace}
              onDeleted={() =>
                setRecaps((rows) =>
                  (rows ?? []).filter((r) => r.id !== recap.id),
                )
              }
            />
          ))}
        </ol>
      )}
    </div>
  );
}

function RecapItem({
  recap,
  worldId,
  isGm,
  onSaved,
  onDeleted,
}: {
  recap: SessionRecapRecord;
  worldId: string;
  isGm: boolean;
  onSaved: (recap: SessionRecapRecord) => void;
  onDeleted: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const played = playedOnLabel(recap.playedOn);

  if (editing) {
    return (
      <li id={recapAnchor(recap.number)} className="scroll-mt-20">
        <RecapForm
          heading={`Session ${recap.number}`}
          initial={recap}
          submitLabel="Keep changes"
          onCancel={() => setEditing(false)}
          onSubmit={async (draft) => {
            onSaved(await updateSessionRecap(recap.id, draft));
            setEditing(false);
          }}
        />
      </li>
    );
  }

  return (
    <li
      id={recapAnchor(recap.number)}
      className="scroll-mt-20"
      data-testid="lore-recap"
    >
      <Card className="grid gap-3 p-5">
        <header className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
          <div>
            <p className="text-xs font-semibold tracking-widest text-primary uppercase">
              Session {recap.number}
              {played ? (
                <span className="ml-2 font-normal tracking-normal text-muted-foreground normal-case">
                  · {played}
                </span>
              ) : null}
            </p>
            <h2 className="text-lg font-semibold">{recap.title}</h2>
          </div>
          {isGm ? (
            <div className="flex gap-2">
              <Button
                size="sm"
                variant="ghost"
                onClick={() => setEditing(true)}
              >
                Edit
              </Button>
              {confirming ? (
                <Button
                  size="sm"
                  variant="danger"
                  onClick={() =>
                    void deleteSessionRecap(recap.id).then(onDeleted)
                  }
                  data-testid="lore-recap-delete-confirm"
                >
                  Delete it
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => setConfirming(true)}
                >
                  Delete
                </Button>
              )}
            </div>
          ) : null}
        </header>
        {recap.body.trim() ? (
          <LoreMarkdownRenderer html={recap.bodyHtml} worldId={worldId} />
        ) : null}
      </Card>
    </li>
  );
}

function RecapForm({
  heading,
  initial,
  submitLabel,
  onSubmit,
  onCancel,
}: {
  heading: string;
  initial?: SessionRecapRecord;
  submitLabel: string;
  onSubmit: (draft: {
    title: string;
    body: string;
    playedOn: string | null;
  }) => Promise<void>;
  onCancel: () => void;
}) {
  const [title, setTitle] = useState(initial?.title ?? "");
  const [playedOn, setPlayedOn] = useState(initial?.playedOn ?? "");
  const [body, setBody] = useState(initial?.body ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  return (
    <Card className="grid gap-3 p-5" data-testid="lore-recap-form">
      <p className="text-xs font-semibold tracking-widest text-primary uppercase">
        {heading}
      </p>
      <form
        className="grid gap-3"
        onSubmit={(event) => {
          event.preventDefault();
          setBusy(true);
          setError(null);
          onSubmit({ title, body, playedOn: playedOn || null })
            .catch((e) => setError(e instanceof Error ? e.message : String(e)))
            .finally(() => setBusy(false));
        }}
      >
        <div className="flex flex-wrap gap-3">
          <label className="grid min-w-48 flex-1 gap-1 text-sm">
            <span className="font-medium">Title</span>
            <Input
              value={title}
              maxLength={200}
              onChange={(e) => setTitle(e.target.value)}
              data-testid="lore-recap-title"
            />
          </label>
          <label className="grid gap-1 text-sm">
            <span className="font-medium">Played on</span>
            <Input
              type="date"
              value={playedOn}
              onChange={(e) => setPlayedOn(e.target.value)}
              data-testid="lore-recap-played-on"
            />
          </label>
        </div>
        <label className="grid gap-1 text-sm">
          <span className="font-medium">What happened</span>
          <textarea
            className="min-h-40 rounded-lg border border-input bg-transparent p-2 text-sm"
            value={body}
            maxLength={100000}
            placeholder="Link the lore that came up: [[The Cracked Cauldron]]"
            onChange={(e) => setBody(e.target.value)}
            data-testid="lore-recap-body"
          />
        </label>
        <p className="text-xs text-muted-foreground">
          Every player reads recaps. A link to lore they can't see reads as
          plain words for them.
        </p>
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        ) : null}
        <div className="flex gap-2">
          <Button
            type="submit"
            disabled={busy || !title.trim()}
            data-testid="lore-recap-save"
          >
            {submitLabel}
          </Button>
          <Button type="button" variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
        </div>
      </form>
    </Card>
  );
}
