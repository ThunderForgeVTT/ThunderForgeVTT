import { useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { Textarea } from "@thunderforge/ui/textarea.tsx";
import {
  FEATURE_IMAGE_GENERATION,
  FEATURE_PICTURE_REFERENCES,
} from "@/api/featureFlags";
import { MAX_PLACE_VIEWS, type PlaceView } from "@/api/pictureReferences";
import { GenerateImageButton } from "@/components/images/GenerateImageButton";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { usePlaceViews } from "@/hooks/usePictureReferences";

/**
 * Spec 129 US2: how a location looks, from one spot or another. Pictures of
 * the place are painted from one of these; the first with a picture is the
 * one suggested. Rendered only for someone who may edit the entry, and only
 * on a location: an entry of another kind keeps its views, unshown.
 */
export function PlaceViewsEditor(props: { worldId: string; entryId: string }) {
  // Views need both switches, as the server's answer does.
  const imagesOn = useFeatureFlag(FEATURE_IMAGE_GENERATION);
  const referencesOn = useFeatureFlag(FEATURE_PICTURE_REFERENCES);
  return imagesOn && referencesOn ? <PlaceViews {...props} /> : null;
}

function PlaceViews({
  worldId,
  entryId,
}: {
  worldId: string;
  entryId: string;
}) {
  const { views, error, refetch, add, update, reorder, remove, upload } =
    usePlaceViews(entryId);
  const [name, setName] = useState("");
  const [words, setWords] = useState("");
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);

  const run = async (change: () => Promise<void>, done: string) => {
    setBusy(true);
    setSaid(null);
    try {
      await change();
      setSaid(done);
      return true;
    } catch (e) {
      setSaid(e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const move = (at: number, to: number) => {
    const ids = (views ?? []).map((v) => v.id);
    const [moved] = ids.splice(at, 1);
    ids.splice(to, 0, moved);
    return run(() => reorder(ids), `Moved to ${to + 1} of ${ids.length}.`);
  };

  const full = (views?.length ?? 0) >= MAX_PLACE_VIEWS;

  return (
    <Card
      className="grid gap-4 p-5"
      role="region"
      aria-label="Views of this place"
      data-testid="place-views"
    >
      <div className="grid gap-1">
        <h2 className="text-sm font-semibold">Views of this place</h2>
        <p className="text-xs text-muted-foreground">
          Pictures of this place are painted from one of these, so it stays the
          same place. Readers don&apos;t see them.
        </p>
      </div>
      {error ? (
        <div className="flex flex-wrap items-center gap-3">
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            onClick={() => void refetch()}
          >
            Retry
          </Button>
        </div>
      ) : null}
      {views ? (
        <>
          <ol className="grid gap-4">
            {views.map((view, at) => (
              <PlaceViewRow
                key={view.id}
                worldId={worldId}
                view={view}
                busy={busy}
                onSave={(n, w) => run(() => update(view.id, n, w), "Saved.")}
                onUpload={(file) =>
                  void run(() => upload(view.id, file), "Picture saved.")
                }
                onApproved={() => void run(refetch, "Picture approved.")}
                onUp={at > 0 ? () => void move(at, at - 1) : undefined}
                onDown={
                  at < views.length - 1
                    ? () => void move(at, at + 1)
                    : undefined
                }
                onRemove={() =>
                  void run(() => remove(view.id), `${view.name} removed.`)
                }
              />
            ))}
          </ol>
          <form
            className="grid gap-3 border-t border-border pt-4"
            onSubmit={(event) => {
              event.preventDefault();
              void run(
                () => add(name.trim(), words.trim()),
                "View added.",
              ).then((added) => {
                if (!added) return;
                setName("");
                setWords("");
              });
            }}
          >
            <div className="grid gap-1">
              <Label htmlFor="place-view-new">New view</Label>
              <Input
                id="place-view-new"
                data-testid="place-view-new"
                maxLength={80}
                placeholder="The gate at dusk"
                value={name}
                disabled={full}
                onChange={(e) => setName(e.target.value)}
              />
            </div>
            <div className="grid gap-1">
              <Label htmlFor="place-view-new-words">What it looks like</Label>
              <Textarea
                id="place-view-new-words"
                data-testid="place-view-new-words"
                maxLength={2000}
                placeholder="an iron gate between two leaning towers"
                value={words}
                disabled={full}
                onChange={(e) => setWords(e.target.value)}
              />
            </div>
            <Button
              type="submit"
              variant="secondary"
              className="justify-self-start"
              disabled={
                busy || full || name.trim() === "" || words.trim() === ""
              }
              data-testid="place-view-add"
            >
              Add view
            </Button>
          </form>
          {full ? (
            <p
              className="text-xs text-muted-foreground"
              data-testid="place-views-full"
            >
              A place can have {MAX_PLACE_VIEWS} views. Remove one to add
              another.
            </p>
          ) : null}
        </>
      ) : null}
      {said ? (
        <p
          role="status"
          className="text-sm text-muted-foreground"
          data-testid="place-views-status"
        >
          {said}
        </p>
      ) : null}
    </Card>
  );
}

function PlaceViewRow({
  worldId,
  view,
  busy,
  onSave,
  onUpload,
  onApproved,
  onUp,
  onDown,
  onRemove,
}: {
  worldId: string;
  view: PlaceView;
  busy: boolean;
  onSave: (name: string, words: string) => Promise<boolean>;
  onUpload: (file: File) => void;
  onApproved: () => void;
  onUp?: () => void;
  onDown?: () => void;
  onRemove: () => void;
}) {
  // Null: what is saved, until the person writes something else. Approving
  // a drawing changes the saved words, which then show here.
  const [writtenName, setWrittenName] = useState<string | null>(null);
  const [writtenWords, setWrittenWords] = useState<string | null>(null);
  const name = writtenName ?? view.name;
  const words = writtenWords ?? view.words;
  const changed = name !== view.name || words !== view.words;
  const { picture } = view;
  const forget = () => {
    setWrittenName(null);
    setWrittenWords(null);
  };

  return (
    <li
      className="grid gap-3 border-t border-border pt-4"
      data-testid="place-view"
    >
      {picture ? (
        <img
          src={picture.url}
          alt={view.name}
          width={picture.width}
          height={picture.height}
          className="h-auto max-h-48 w-auto max-w-full justify-self-start rounded-md border border-border object-contain"
          data-testid="place-view-picture"
        />
      ) : (
        <p
          className="text-sm text-muted-foreground"
          data-testid="place-view-none"
        >
          No picture yet
        </p>
      )}
      <div className="grid gap-1">
        <Label htmlFor={`place-view-name-${view.id}`}>Name</Label>
        <Input
          id={`place-view-name-${view.id}`}
          data-testid="place-view-name"
          maxLength={80}
          value={name}
          onChange={(e) => setWrittenName(e.target.value)}
        />
      </div>
      <div className="grid gap-1">
        <Label htmlFor={`place-view-words-${view.id}`}>
          What it looks like
        </Label>
        <Textarea
          id={`place-view-words-${view.id}`}
          data-testid="place-view-words"
          maxLength={2000}
          value={words}
          onChange={(e) => setWrittenWords(e.target.value)}
        />
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={
            busy || !changed || name.trim() === "" || words.trim() === ""
          }
          aria-label={`Save ${view.name}`}
          data-testid="place-view-save"
          onClick={() =>
            void onSave(name.trim(), words.trim()).then(
              (saved) => saved && forget(),
            )
          }
        >
          Save
        </Button>
        <GenerateImageButton
          worldId={worldId}
          target={{ kind: "PLACE_VIEW", id: view.id, role: null }}
          slotLabel="view"
          defaultShape="LANDSCAPE"
          ofWhat={`: ${view.name}`}
          label="Draw"
          words={words}
          onAccepted={() => {
            setWrittenWords(null);
            onApproved();
          }}
        />
        <input
          type="file"
          accept="image/*"
          className="text-xs"
          disabled={busy}
          aria-label={`${picture ? "Replace" : "Upload"} picture of ${view.name}`}
          data-testid="place-view-input"
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) onUpload(file);
          }}
        />
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={busy || !onUp}
          aria-label={`Move ${view.name} up`}
          data-testid="place-view-up"
          onClick={onUp}
        >
          Up
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={busy || !onDown}
          aria-label={`Move ${view.name} down`}
          data-testid="place-view-down"
          onClick={onDown}
        >
          Down
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={busy}
          aria-label={`Remove ${view.name}`}
          data-testid="place-view-remove"
          onClick={onRemove}
        >
          Remove
        </Button>
      </div>
    </li>
  );
}
