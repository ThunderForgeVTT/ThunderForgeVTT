import { useCallback, useEffect, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import {
  addObjectiveTask,
  deleteObjective,
  getObjective,
  setObjectiveStatus,
  updateObjective,
} from "@/api/objectives";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { LoreMarkdownRenderer } from "@/pages/world/lore/LoreMarkdownRenderer";
import { RevealControl } from "@/pages/world/reveals/RevealControl";
import {
  objectiveProgress,
  type ObjectiveRecord,
  type ObjectiveStatus,
} from "@/types/objectives";
import { ObjectiveEditor } from "./ObjectiveEditor";
import { ObjectiveTaskRow } from "./ObjectiveTaskRow";
import { ObjectiveLogList } from "./ObjectiveLogList";
import { RewardsCard } from "./RewardsCard";
import { useObjectivesChanged } from "./useObjectives";
import { AiAssistedTag } from "@thunderforge/ui/ai-assisted-tag.tsx";

const STATUS_WORDS: Record<ObjectiveStatus, string> = {
  ACTIVE: "Active",
  COMPLETED: "Completed",
  FAILED: "Failed",
};

/**
 * Spec 106 US1 and US3: `/world/:id/objectives/:objectiveId`. A reader sees
 * what they may see of it; the Game Master writes it, shows it, adds its
 * sub-tasks and settles them, and completes, fails or reopens it.
 */
export default function ObjectiveDetailPage() {
  const { world, isGm } = useWorldFrame();
  const worldId = world.id;
  const { objectiveId = "" } = useParams();
  const navigate = useNavigate();
  const [objective, setObjective] = useState<
    ObjectiveRecord | null | undefined
  >(undefined);
  const [editing, setEditing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    getObjective(worldId, objectiveId)
      .then(setObjective)
      .catch((err: unknown) =>
        setError(err instanceof Error ? err.message : String(err)),
      );
  }, [worldId, objectiveId]);
  useEffect(load, [load]);
  useObjectivesChanged(worldId, load);

  const run = async (work: () => Promise<ObjectiveRecord | unknown>) => {
    setBusy(true);
    setError(null);
    try {
      const result = await work();
      if (result && typeof result === "object" && "id" in result) {
        setObjective(result as ObjectiveRecord);
      } else {
        load();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const [newTask, setNewTask] = useState("");
  const [newOptional, setNewOptional] = useState(false);
  const [newHidden, setNewHidden] = useState(false);

  if (objective === undefined) {
    return error ? (
      <p role="alert" className="text-sm text-destructive">
        {error}
      </p>
    ) : (
      <Loader label="Loading objective" />
    );
  }
  if (objective === null) {
    return (
      <div className="grid gap-2" data-testid="objective-not-found">
        <p>This objective is not here, or has not been shared with you.</p>
        <Link to={`/world/${worldId}/objectives`} className="underline">
          All objectives
        </Link>
      </div>
    );
  }

  const { done, required } = objectiveProgress(objective);
  return (
    <article className="grid min-w-0 gap-6" data-testid="objective-detail">
      <SEO
        title={`${world.name} — ${objective.title}`}
        description="An objective of this world."
        canonicalPath={`/world/${worldId}/objectives/${objective.id}`}
        noindex
      />
      <Link
        to={`/world/${worldId}/objectives`}
        className="text-sm underline underline-offset-4"
      >
        All objectives
      </Link>
      <header className="grid gap-2">
        <h2 className="text-2xl font-semibold" data-testid="objective-title">
          {objective.title}
        </h2>
        {objective.aiAssisted ? (
          <AiAssistedTag tag={objective.aiAssisted} className="w-fit" />
        ) : null}
        <p className="flex flex-wrap gap-3 text-sm text-muted-foreground">
          <span data-testid="objective-status">
            {STATUS_WORDS[objective.status]}
          </span>
          {required > 0 ? (
            <span data-testid="objective-progress">
              {done} of {required} done
            </span>
          ) : null}
          {objective.secret ? <span>Shown to your character only</span> : null}
          {objective.giver ? (
            <span data-testid="objective-giver">
              Given by{" "}
              <Link to={objective.giver.href}>{objective.giver.title}</Link>
            </span>
          ) : null}
          {objective.place ? (
            <span data-testid="objective-place">
              At <Link to={objective.place.href}>{objective.place.title}</Link>
            </span>
          ) : null}
          {objective.tags.map((t) => (
            <Link
              key={t}
              to={`/world/${worldId}/objectives?tag=${encodeURIComponent(t)}`}
            >
              #{t}
            </Link>
          ))}
        </p>
      </header>

      {editing ? (
        <ObjectiveEditor
          worldId={worldId}
          objective={objective}
          onCancel={() => setEditing(false)}
          onSave={async (input) => {
            setObjective(await updateObjective(objective.id, input));
            setEditing(false);
          }}
        />
      ) : objective.bodyHtml ? (
        <div data-testid="objective-body">
          <LoreMarkdownRenderer html={objective.bodyHtml} />
        </div>
      ) : null}

      <section className="grid gap-2" aria-labelledby="objective-tasks">
        <h3 id="objective-tasks" className="font-semibold">
          Steps
        </h3>
        {objective.tasks.length === 0 ? (
          <p className="text-sm text-muted-foreground italic">No steps.</p>
        ) : (
          <ol className="grid gap-2" data-testid="objective-tasks">
            {objective.tasks.map((task) => (
              <ObjectiveTaskRow
                key={task.id}
                worldId={worldId}
                task={task}
                isGm={isGm}
                busy={busy}
                run={run}
              />
            ))}
          </ol>
        )}
        {isGm ? (
          <form
            className="grid gap-2 rounded-xl border border-border p-3"
            onSubmit={(event) => {
              event.preventDefault();
              if (!newTask.trim()) return;
              void run(async () => {
                const next = await addObjectiveTask(objective.id, {
                  title: newTask,
                  optional: newOptional,
                  hidden: newHidden,
                });
                setNewTask("");
                setNewOptional(false);
                setNewHidden(false);
                return next;
              });
            }}
            data-testid="objective-task-new"
          >
            <div className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
              <Input
                value={newTask}
                onChange={(e) => setNewTask(e.target.value)}
                placeholder="A step on the way"
                aria-label="New step"
                data-testid="objective-task-new-title"
              />
              <Button
                type="submit"
                disabled={busy || !newTask.trim()}
                data-testid="objective-task-add"
              >
                Add step
              </Button>
            </div>
            <div className="flex flex-wrap gap-4 text-sm">
              <label className="flex items-center gap-2">
                <Checkbox
                  checked={newOptional}
                  onCheckedChange={(c) => setNewOptional(c === true)}
                  data-testid="objective-task-new-optional"
                />
                Optional
              </label>
              <label className="flex items-center gap-2">
                <Checkbox
                  checked={newHidden}
                  onCheckedChange={(c) => setNewHidden(c === true)}
                  data-testid="objective-task-new-hidden"
                />
                Hidden until shown
              </label>
            </div>
          </form>
        ) : null}
      </section>

      <RewardsCard
        worldId={worldId}
        objective={objective}
        isGm={isGm}
        run={run}
        onChanged={load}
      />

      <section className="grid gap-2" aria-labelledby="objective-history">
        <h3 id="objective-history" className="font-semibold">
          History
        </h3>
        <ObjectiveLogList
          worldId={worldId}
          filter={{ objectiveId: objective.id }}
        />
      </section>

      {isGm ? (
        <section className="grid gap-3" aria-label="Game Master">
          <div className="flex flex-wrap gap-2">
            {!editing ? (
              <Button
                variant="secondary"
                icon="quill"
                onClick={() => setEditing(true)}
                data-testid="objective-edit"
              >
                Edit
              </Button>
            ) : null}
            {objective.status === "ACTIVE" ? (
              <>
                <Button
                  variant="secondary"
                  disabled={busy}
                  onClick={() =>
                    void run(() =>
                      setObjectiveStatus(objective.id, "COMPLETED"),
                    )
                  }
                  data-testid="objective-complete"
                >
                  Complete
                </Button>
                <Button
                  variant="ghost"
                  disabled={busy}
                  onClick={() =>
                    void run(() => setObjectiveStatus(objective.id, "FAILED"))
                  }
                  data-testid="objective-fail"
                >
                  Fail
                </Button>
              </>
            ) : (
              <Button
                variant="secondary"
                disabled={busy}
                onClick={() =>
                  void run(() => setObjectiveStatus(objective.id, "ACTIVE"))
                }
                data-testid="objective-reopen"
              >
                Reopen
              </Button>
            )}
            <Button
              variant="ghost"
              icon="trash"
              disabled={busy}
              onClick={() => {
                if (
                  !window.confirm(
                    `Delete "${objective.title}"? What it granted stays granted.`,
                  )
                )
                  return;
                void run(async () => {
                  await deleteObjective(objective.id);
                  void navigate(`/world/${worldId}/objectives`);
                  return true;
                });
              }}
              data-testid="objective-delete"
            >
              Delete
            </Button>
          </div>
          <div data-testid="objective-reveal">
            <RevealControl
              worldId={worldId}
              target="OBJECTIVE"
              targetId={objective.id}
              note="Shown, the objective appears on those players' lists, with every step that is not hidden."
              onChanged={load}
            />
          </div>
        </section>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </article>
  );
}
