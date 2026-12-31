import { useEffect, useId, useRef, useState, type RefObject } from "react";
import { Link2 } from "lucide-react";
import type { AffiliationKind } from "@/api/actorsGallery";
import { getLoreTitles } from "@/api/lore";
import { cn } from "@/lib/utils";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import {
  AFFILIATION,
  AFFILIATION_MAX,
  draftFor,
  suggestionsFor,
  type AffiliationDraft,
  type LoreTitle,
} from "./affiliation";

/** The places or factions of this world's lore that this reader may read. */
function useLoreTitles(worldId: string, loreKind: string) {
  const [read, setRead] = useState<{
    entries: LoreTitle[];
    failed: boolean;
  }>({ entries: [], failed: false });
  useEffect(() => {
    let live = true;
    getLoreTitles(worldId)
      .then((all) => {
        if (!live) return;
        const entries = all
          .filter((entry) => entry.kind === loreKind)
          .sort((a, b) => a.title.localeCompare(b.title));
        setRead({ entries, failed: false });
      })
      .catch(() => live && setRead({ entries: [], failed: true }));
    return () => {
      live = false;
    };
  }, [worldId, loreKind]);
  return read;
}

/**
 * Closes the list when the field loses the focus. When a press took it, only
 * once the press is over: closing moves whatever is below the list, and the
 * button being pressed would slip away from under the pointer.
 */
function useCloseOnBlur(
  field: RefObject<HTMLInputElement | null>,
  close: () => void,
) {
  const pressing = useRef(false);
  useEffect(() => {
    const down = () => (pressing.current = true);
    const up = () => (pressing.current = false);
    window.addEventListener("mousedown", down, true);
    window.addEventListener("mouseup", up, true);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("mouseup", up, true);
    };
  }, []);
  return () => {
    if (!pressing.current) return close();
    window.addEventListener(
      "mouseup",
      // After the click that follows the release.
      () =>
        setTimeout(() => {
          if (document.activeElement !== field.current) close();
        }),
      { once: true },
    );
  };
}

/**
 * Spec 132 US5: a home town or faction. Typing offers the lore entries that
 * fit; anything else stays what was typed. The list opens in the page's own
 * flow, so it works the same inside a dialog and on a phone.
 */
export function AffiliationField({
  worldId,
  kind,
  draft,
  onDraft,
  disabled = false,
}: {
  worldId: string;
  kind: AffiliationKind;
  draft: AffiliationDraft;
  onDraft: (draft: AffiliationDraft) => void;
  disabled?: boolean;
}) {
  const { label, thing, loreKind } = AFFILIATION[kind];
  const { entries, failed } = useLoreTitles(worldId, loreKind);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const id = useId();
  const field = useRef<HTMLInputElement>(null);
  const onBlur = useCloseOnBlur(field, () => setOpen(false));
  const suggestions = draft.loreEntryId
    ? []
    : suggestionsFor(draft.text, entries);
  const listed = open && suggestions.length > 0;
  const choose = (entry: LoreTitle) => {
    onDraft({ text: entry.title, loreEntryId: entry.id });
    setOpen(false);
    setActive(-1);
  };
  const move = (by: number) => {
    setOpen(true);
    setActive((now) => {
      const count = suggestions.length;
      if (count === 0) return -1;
      return now < 0 ? (by > 0 ? 0 : count - 1) : (now + by + count) % count;
    });
  };
  const testId = `affiliation-${kind.toLowerCase()}`;
  return (
    <div className="grid min-w-0 gap-2">
      <Label htmlFor={id}>{label}</Label>
      <Input
        ref={field}
        id={id}
        role="combobox"
        autoComplete="off"
        aria-autocomplete="list"
        aria-expanded={listed}
        aria-controls={listed ? `${id}-list` : undefined}
        aria-activedescendant={
          listed && active >= 0 ? `${id}-${active}` : undefined
        }
        aria-describedby={`${id}-hint`}
        className="max-sm:h-11"
        maxLength={AFFILIATION_MAX}
        disabled={disabled}
        value={draft.text}
        onFocus={() => setOpen(true)}
        onBlur={onBlur}
        onChange={(event) => {
          onDraft(draftFor(event.target.value, entries));
          setOpen(true);
          setActive(-1);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            move(event.key === "ArrowDown" ? 1 : -1);
          } else if (event.key === "Enter" && listed && suggestions[active]) {
            event.preventDefault();
            choose(suggestions[active]);
          } else if (event.key === "Escape" && listed) {
            event.preventDefault();
            setOpen(false);
            setActive(-1);
          }
        }}
        data-testid={testId}
      />
      {listed ? (
        <ul
          id={`${id}-list`}
          role="listbox"
          aria-label={`${label} from your lore`}
          className="grid max-h-56 overflow-y-auto rounded-lg border border-border bg-popover p-1 text-popover-foreground"
        >
          {suggestions.map((entry, index) => (
            <li
              key={entry.id}
              id={`${id}-${index}`}
              role="option"
              aria-selected={index === active}
              // The field keeps the focus, so its blur doesn't take the list
              // away before the choice lands.
              onPointerDown={(event) => event.preventDefault()}
              onClick={() => choose(entry)}
              className={cn(
                "cursor-pointer rounded-md px-2 py-1.5 text-sm wrap-anywhere hover:bg-muted max-sm:py-2.5",
                index === active && "bg-muted",
              )}
              data-testid={`${testId}-option`}
            >
              {entry.title}
            </li>
          ))}
        </ul>
      ) : null}
      <p
        id={`${id}-hint`}
        className="text-sm text-muted-foreground"
        data-testid={`${testId}-hint`}
      >
        {draft.loreEntryId ? (
          <>
            <Link2
              aria-hidden="true"
              className="mr-1 inline size-3.5 align-text-bottom"
            />
            Linked to the lore entry. Shown to anyone who may read it.
          </>
        ) : draft.text.trim() ? (
          "Kept as text. Anyone who can see the actor can see it."
        ) : failed ? (
          `Your lore couldn't be read, so no ${thing} is offered. You can still type one.`
        ) : entries.length > 0 ? (
          `Choose a ${thing} from your lore, or type one.`
        ) : (
          `Type one. A lore entry of kind ${label === "Faction" ? "Faction" : "Location"} would be offered here.`
        )}
      </p>
    </div>
  );
}
