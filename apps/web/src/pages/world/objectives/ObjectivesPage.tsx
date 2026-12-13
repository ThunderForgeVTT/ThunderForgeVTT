import { useEffect, useState } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import {
  createObjective,
  getObjectiveTags,
  reorderObjectives,
} from "@/api/objectives";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import {
  objectiveProgress,
  type ObjectiveRecord,
  type ObjectiveStatus,
} from "@/types/objectives";
import { useWorldObjectives } from "./useObjectives";

const STATUS_WORDS: Record<ObjectiveStatus, string> = {
  ACTIVE: "Active",
  COMPLETED: "Completed",
  FAILED: "Failed",
};

/**
 * Spec 106 US1: `/world/:id/objectives`, the world's objectives in the Game
 * Master's order, narrowed by status, tag and words. The Game Master writes
 * new ones here, hidden until shown; a player sees only what was shown to
 * them, and the list follows every change live.
 */
export default function ObjectivesPage() {
  const { world, isGm } = useWorldFrame();
  const worldId = world.id;
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const status = (params.get("status") as ObjectiveStatus | null) ?? null;
  const tag = params.get("tag");
  const search = params.get("q") ?? "";
  const { objectives, error, refetch } = useWorldObjectives(worldId, {
    status,
    tag,
    search,
  });
  const [tags, setTags] = useState<string[]>([]);
  useEffect(() => {
    let active = true;
    getObjectiveTags(worldId)
      .then((rows) => active && setTags(rows))
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [worldId, objectives]);

  const setParam = (key: string, value: string | null) => {
    const next = new URLSearchParams(params);
    if (value) next.set(key, value);
    else next.delete(key);
    setParams(next, { replace: true, preventScrollReset: true });
  };

  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [writeError, setWriteError] = useState<string | null>(null);
  const create = async () => {
    if (!title.trim() || busy) return;
    setBusy(true);
    setWriteError(null);
    try {
      const created = await createObjective(worldId, { title });
      void navigate(`/world/${worldId}/objectives/${created.id}`);
    } catch (err) {
      setWriteError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  };

  const move = async (list: ObjectiveRecord[], index: number, by: number) => {
    const ids = list.map((o) => o.id);
    const [id] = ids.splice(index, 1);
    ids.splice(index + by, 0, id);
    try {
      await reorderObjectives(worldId, ids);
      refetch();
    } catch (err) {
      setWriteError(err instanceof Error ? err.message : String(err));
    }
  };
  const filtered = Boolean(status || tag || search.trim());

  return (
    <div className="grid min-w-0 gap-6" data-testid="objectives-page">
      <SEO
        title={`${world.name} — Objectives`}
        description="What this table is after."
        canonicalPath={`/world/${worldId}/objectives`}
        noindex
      />
      <header className="grid gap-1">
        <h2 className="text-2xl font-semibold">Objectives</h2>
        <p className="max-w-[70ch] text-sm text-muted-foreground">
          {isGm
            ? "What the table is after. A new objective is yours alone until you show it."
            : "What your table is after, as the Game Master has shared it."}
        </p>
        <Link
          to={`/world/${worldId}/objectives/log`}
          className="text-sm underline underline-offset-4"
          data-testid="objectives-log-link"
        >
          What has happened
        </Link>
      </header>

      <div
        className="flex flex-wrap items-center gap-2"
        data-testid="objectives-filters"
      >
        <Input
          className="max-w-xs"
          value={search}
          onChange={(event) => setParam("q", event.target.value)}
          placeholder="Search objectives"
          aria-label="Search objectives"
          data-testid="objectives-search"
        />
        <select
          className="rounded-lg border border-input bg-transparent px-2 py-1.5 text-sm"
          value={status ?? ""}
          onChange={(event) => setParam("status", event.target.value || null)}
          aria-label="Status"
          data-testid="objectives-status-filter"
        >
          <option value="">Any status</option>
          {(Object.keys(STATUS_WORDS) as ObjectiveStatus[]).map((s) => (
            <option key={s} value={s}>
              {STATUS_WORDS[s]}
            </option>
          ))}
        </select>
        {tags.length > 0 ? (
          <select
            className="rounded-lg border border-input bg-transparent px-2 py-1.5 text-sm"
            value={tag ?? ""}
            onChange={(event) => setParam("tag", event.target.value || null)}
            aria-label="Tag"
            data-testid="objectives-tag-filter"
          >
            <option value="">Any tag</option>
            {tags.map((t) => (
              <option key={t} value={t}>
                {t}
              </option>
            ))}
          </select>
        ) : null}
      </div>

      {error ? (
        <p className="text-sm text-destructive" role="alert">
          The objectives could not be loaded: {error}
        </p>
      ) : objectives === null ? (
        <Loader label="Loading objectives" />
      ) : objectives.length === 0 ? (
        <p
          className="text-sm text-muted-foreground italic"
          data-testid="objectives-empty"
        >
          {filtered
            ? "No objective matches."
            : isGm
              ? "No objectives yet. Write the first below."
              : "Nothing has been shared with you yet."}
        </p>
      ) : (
        <ol className="grid gap-2" data-testid="objectives-list">
          {objectives.map((objective, index) => {
            const { done, required } = objectiveProgress(objective);
            return (
              <li
                key={objective.id}
                className="flex items-start gap-3 rounded-xl border border-border p-3"
                data-testid={`objective-row-${objective.id}`}
              >
                <div className="grid min-w-0 flex-1 gap-1">
                  <Link
                    to={`/world/${worldId}/objectives/${objective.id}`}
                    className="font-semibold hover:underline"
                    data-testid="objective-row-title"
                  >
                    {objective.title}
                  </Link>
                  <p className="flex flex-wrap gap-2 text-xs text-muted-foreground">
                    <span data-testid="objective-row-status">
                      {STATUS_WORDS[objective.status]}
                    </span>
                    {required > 0 ? (
                      <span data-testid="objective-row-progress">
                        {done} of {required}
                      </span>
                    ) : null}
                    {objective.secret ? <span>Only you</span> : null}
                    {isGm && objective.shownTo.length === 0 ? (
                      <span data-testid="objective-row-hidden">Hidden</span>
                    ) : null}
                    {objective.tags.map((t) => (
                      <span key={t}>#{t}</span>
                    ))}
                  </p>
                </div>
                {isGm && !filtered ? (
                  <div className="flex gap-1">
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={index === 0}
                      aria-label={`Move ${objective.title} up`}
                      onClick={() => void move(objectives, index, -1)}
                    >
                      ↑
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={index === objectives.length - 1}
                      aria-label={`Move ${objective.title} down`}
                      onClick={() => void move(objectives, index, 1)}
                    >
                      ↓
                    </Button>
                  </div>
                ) : null}
              </li>
            );
          })}
        </ol>
      )}

      {isGm ? (
        <form
          className="grid gap-3 rounded-xl border border-border p-4"
          onSubmit={(event) => {
            event.preventDefault();
            void create();
          }}
          data-testid="objective-new"
        >
          <h3 className="font-semibold">New objective</h3>
          <div className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
            <Input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              placeholder="Clear the chapel of ghouls"
              aria-label="New objective title"
              disabled={busy}
              data-testid="objective-new-title"
            />
            <Button
              type="submit"
              icon="quill"
              disabled={busy || !title.trim()}
              data-testid="objective-new-create"
            >
              {busy ? "Writing…" : "Write it"}
            </Button>
          </div>
          {writeError ? (
            <p className="text-sm text-destructive" role="alert">
              {writeError}
            </p>
          ) : null}
        </form>
      ) : null}
    </div>
  );
}
