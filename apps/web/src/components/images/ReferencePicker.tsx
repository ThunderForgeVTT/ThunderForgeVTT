import { Button } from "@thunderforge/ui/button/Button.tsx";
import type { SuggestedReference } from "@/api/pictureReferences";
import { useId, useState } from "react";
import {
  addable,
  atCharacterLimit,
  MAX_CHARACTERS,
  withView,
  type ReferenceSubject,
} from "./referenceChoice";

/**
 * Spec 129 (contracts/ui.md, "Generate dialog"): the approved pictures this
 * one is painted from, each of which can be turned off before asking. A
 * place with several views offers the choice between them; one picture is
 * painted from one view at most. Other characters and places can be added;
 * one without a picture says so, with a link to draw it.
 */
export function ReferencePicker({
  references,
  views: ownViews = [],
  subjects = [],
  picturesOf,
  onChange,
  disabled,
}: {
  references: SuggestedReference[];
  /** The place's views that have a picture. */
  views?: SuggestedReference[];
  /** The characters and places that can be added. */
  subjects?: ReferenceSubject[];
  /** The approved pictures of one of them, asked for when it is added. */
  picturesOf?: (subject: ReferenceSubject) => Promise<SuggestedReference[]>;
  onChange: (references: SuggestedReference[]) => void;
  disabled?: boolean;
}) {
  const addId = useId();
  // The views of the place last added, in place of the target's own.
  const [addedViews, setAddedViews] = useState<SuggestedReference[] | null>(
    null,
  );
  const [picked, setPicked] = useState("");
  const [adding, setAdding] = useState(false);
  const [without, setWithout] = useState<ReferenceSubject | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const views = addedViews ?? ownViews;
  const choosesView = views.length > 1;
  const left = addable(subjects, references);
  const chosen = left.find((s) => keyOf(s) === picked) ?? null;
  const offersMore = picturesOf !== undefined && subjects.length > 0;
  if (references.length === 0 && !choosesView && !offersMore) return null;

  const add = async (subject: ReferenceSubject) => {
    if (!picturesOf) return;
    setAdding(true);
    setWithout(null);
    setFailed(null);
    try {
      const pictures = await picturesOf(subject);
      if (pictures.length === 0) {
        setWithout(subject);
      } else if (subject.kind === "VIEW") {
        setAddedViews(pictures);
        onChange(withView(references, pictures[0]));
        setPicked("");
      } else {
        onChange([...references, pictures[0]]);
        setPicked("");
      }
    } catch (e) {
      setFailed(e instanceof Error ? e.message : String(e));
    } finally {
      setAdding(false);
    }
  };
  const view = references.find((r) => r.kind === "VIEW");
  return (
    <div className="grid gap-1" data-testid="reference-picker">
      <p className="text-sm font-medium" id="reference-picker-label">
        Painted from
      </p>
      <ul
        className="flex min-w-0 flex-wrap gap-2"
        aria-labelledby="reference-picker-label"
      >
        {references.map((reference) => (
          <li
            key={`${reference.kind}-${reference.id}`}
            className="flex min-w-0 items-center gap-2 rounded-md border border-border py-1 pl-1"
            data-testid="reference-chip"
          >
            <img
              src={reference.picture.url}
              alt=""
              className="size-9 rounded object-cover"
            />
            <span className="min-w-0 text-sm [overflow-wrap:anywhere]">
              {reference.name}
            </span>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="min-h-11"
              disabled={disabled}
              aria-label={`Don't paint from ${reference.name}`}
              data-testid="reference-chip-remove"
              onClick={() =>
                onChange(references.filter((other) => other !== reference))
              }
            >
              Remove
            </Button>
          </li>
        ))}
      </ul>
      {choosesView ? (
        <label className="flex min-w-0 flex-wrap items-center gap-2 text-sm">
          View of the place
          <select
            className="min-h-11 min-w-0 rounded-md border border-border bg-background px-2"
            data-testid="reference-view-choice"
            disabled={disabled}
            value={view?.id ?? ""}
            onChange={(event) =>
              onChange(
                withView(
                  references,
                  views.find((v) => v.id === event.target.value) ?? null,
                ),
              )
            }
          >
            <option value="">None</option>
            {views.map((v) => (
              <option key={v.id} value={v.id}>
                {v.name}
              </option>
            ))}
          </select>
        </label>
      ) : null}
      {offersMore ? (
        <div className="flex min-w-0 flex-wrap items-center gap-2 text-sm">
          <label htmlFor={addId}>Add a character or place</label>
          <select
            id={addId}
            className="min-h-11 max-w-full min-w-0 rounded-md border border-border bg-background px-2"
            data-testid="reference-add-choice"
            disabled={disabled || adding}
            value={chosen ? picked : ""}
            onChange={(event) => {
              setPicked(event.target.value);
              setWithout(null);
            }}
          >
            <option value="">Choose</option>
            {GROUPS.map(([kind, label]) => {
              const inGroup = left.filter((s) => s.kind === kind);
              return inGroup.length > 0 ? (
                <optgroup key={kind} label={label}>
                  {inGroup.map((s) => (
                    <option key={s.id} value={keyOf(s)}>
                      {s.name}
                    </option>
                  ))}
                </optgroup>
              ) : null;
            })}
          </select>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            className="min-h-11"
            disabled={disabled || adding || chosen === null}
            data-testid="reference-add"
            onClick={() => chosen && void add(chosen)}
          >
            Add
          </Button>
        </div>
      ) : null}
      {offersMore && atCharacterLimit(references) ? (
        <p
          className="text-xs text-muted-foreground"
          data-testid="reference-limit"
        >
          A picture can be painted from {MAX_CHARACTERS} characters at most.
        </p>
      ) : null}
      {without ? (
        <p role="status" className="text-sm" data-testid="reference-needed">
          {without.name} has no approved{" "}
          {without.kind === "SHEET" ? "reference sheet" : "view"} yet.{" "}
          <a
            className="underline"
            href={without.drawAt}
            target="_blank"
            rel="noreferrer"
          >
            Draw one in a new tab
          </a>
          , then add {without.name} again.
        </p>
      ) : null}
      {failed ? (
        <p role="alert" className="text-sm text-destructive">
          {failed}
        </p>
      ) : null}
    </div>
  );
}

const GROUPS = [
  ["SHEET", "Characters"],
  ["VIEW", "Places"],
] as const;

function keyOf(subject: ReferenceSubject): string {
  return `${subject.kind}:${subject.id}`;
}
