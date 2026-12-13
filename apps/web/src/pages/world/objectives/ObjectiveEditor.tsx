import { useEffect, useState } from "react";
import { getWorldActors } from "@/api/actors";
import { getWorldLoreEntries } from "@/api/lore";
import { getScenes } from "@/api/scenes";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Textarea } from "@thunderforge/ui/textarea.tsx";
import type { ObjectiveInput, ObjectiveRecord } from "@/types/objectives";

type Choice = { id: string; label: string };

/**
 * Spec 106 (FR-001, FR-002): the Game Master's form for an objective's
 * words, its giver, its place and its tags. The body takes `[[links]]`
 * like lore does.
 */
export function ObjectiveEditor({
  worldId,
  objective,
  onSave,
  onCancel,
}: {
  worldId: string;
  objective: ObjectiveRecord;
  onSave: (input: ObjectiveInput) => Promise<void>;
  onCancel: () => void;
}) {
  const [title, setTitle] = useState(objective.title);
  const [body, setBody] = useState(objective.body);
  const [giver, setGiver] = useState(objective.giver?.id ?? "");
  const [place, setPlace] = useState(
    objective.place
      ? `${objective.place.kind === "SCENE" ? "scene" : "lore"}:${objective.place.id}`
      : "",
  );
  const [tags, setTags] = useState(objective.tags.join(", "));
  const [actors, setActors] = useState<Choice[]>([]);
  const [lore, setLore] = useState<Choice[]>([]);
  const [scenes, setScenes] = useState<Choice[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void Promise.allSettled([
      getWorldActors(worldId),
      getWorldLoreEntries(worldId),
      getScenes(worldId),
    ]).then(([a, l, s]) => {
      if (!active) return;
      if (a.status === "fulfilled")
        setActors(a.value.map((x) => ({ id: x.id, label: x.label })));
      if (l.status === "fulfilled")
        setLore(l.value.map((x) => ({ id: x.id, label: x.title })));
      if (s.status === "fulfilled")
        setScenes(s.value.map((x) => ({ id: x.sceneId, label: x.name })));
    });
    return () => {
      active = false;
    };
  }, [worldId]);

  const save = async () => {
    setBusy(true);
    setError(null);
    const [kind, placeId] = place ? place.split(":") : [null, null];
    try {
      await onSave({
        title,
        body,
        giverActorId: giver || null,
        placeLoreEntryId: kind === "lore" ? placeId : null,
        placeSceneId: kind === "scene" ? placeId : null,
        tags: tags
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean),
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const select =
    "rounded-lg border border-input bg-transparent px-2 py-1.5 text-sm";
  return (
    <form
      className="grid gap-3 rounded-xl border border-border p-4"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
      data-testid="objective-editor"
    >
      <label className="grid gap-1 text-sm">
        Title
        <Input
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          data-testid="objective-edit-title"
        />
      </label>
      <label className="grid gap-1 text-sm">
        What it is about
        <Textarea
          value={body}
          rows={6}
          onChange={(e) => setBody(e.target.value)}
          placeholder="Link people, places and lore with [[their name]]."
          data-testid="objective-edit-body"
        />
      </label>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="grid gap-1 text-sm">
          Given by
          <select
            className={select}
            value={giver}
            onChange={(e) => setGiver(e.target.value)}
            data-testid="objective-edit-giver"
          >
            <option value="">No one</option>
            {actors.map((a) => (
              <option key={a.id} value={a.id}>
                {a.label}
              </option>
            ))}
          </select>
        </label>
        <label className="grid gap-1 text-sm">
          Where
          <select
            className={select}
            value={place}
            onChange={(e) => setPlace(e.target.value)}
            data-testid="objective-edit-place"
          >
            <option value="">Nowhere in particular</option>
            {lore.length > 0 ? (
              <optgroup label="Lore">
                {lore.map((l) => (
                  <option key={l.id} value={`lore:${l.id}`}>
                    {l.label}
                  </option>
                ))}
              </optgroup>
            ) : null}
            {scenes.length > 0 ? (
              <optgroup label="Scenes">
                {scenes.map((s) => (
                  <option key={s.id} value={`scene:${s.id}`}>
                    {s.label}
                  </option>
                ))}
              </optgroup>
            ) : null}
          </select>
        </label>
      </div>
      <label className="grid gap-1 text-sm">
        Tags, separated by commas
        <Input
          value={tags}
          onChange={(e) => setTags(e.target.value)}
          placeholder="main story, hollowmere"
          data-testid="objective-edit-tags"
        />
      </label>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <div className="flex gap-2">
        <Button
          type="submit"
          disabled={busy || !title.trim()}
          data-testid="objective-edit-save"
        >
          {busy ? "Saving…" : "Save"}
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
