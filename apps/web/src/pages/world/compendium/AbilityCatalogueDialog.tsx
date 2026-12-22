import { useEffect, useMemo, useState } from "react";
import type {
  AbilityCatalogue,
  AbilityCatalogueEntry,
} from "@thunderforge/host";
import { createAbility } from "@/api/abilities";
import { setAbilityRules } from "@/api/saves";
import type { AbilityClassification } from "@/types/ability";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { loadAbilityCatalogue } from "./systemAbilityCatalogue";

/**
 * Spec 126 FR-036: a Game Master adds abilities their game system ships as
 * generated data (5e: the SRD 5.2.1's spells) to the world, each with the
 * rules its text was read into.
 *
 * Loaded lazily by the abilities tab, and the catalogue itself is a dynamic
 * import, so neither is in the page's chunk. Adding is the same two writes
 * a Game Master could make by hand (create the ability, set its rules), so
 * the server authorizes each as it always does; an ability whose rules were
 * refused stays, and the dialog says so.
 */
export interface AbilityCatalogueDialogProps {
  worldId: string;
  gameSystemId: string;
  open: boolean;
  onOpenChange(open: boolean): void;
  /** After each ability is added, so the list can read itself again. */
  onAdded(): void;
}

/** A list a person scrolls, not the whole book at once. */
const SHOWN = 50;

type Added = "adding" | "added" | { problem: string };

export default function AbilityCatalogueDialog({
  worldId,
  gameSystemId,
  open,
  onOpenChange,
  onAdded,
}: AbilityCatalogueDialogProps) {
  const [catalogue, setCatalogue] = useState<AbilityCatalogue | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [added, setAdded] = useState<Record<string, Added>>({});

  useEffect(() => {
    if (!open) return;
    let live = true;
    loadAbilityCatalogue(gameSystemId)
      .then((loaded) => {
        if (live) setCatalogue(loaded);
      })
      .catch((err: unknown) => {
        if (live) {
          setFailed(err instanceof Error ? err.message : "It did not load.");
        }
      });
    return () => {
      live = false;
    };
  }, [open, gameSystemId]);

  const matching = useMemo(() => {
    const wanted = query.trim().toLowerCase();
    const all = catalogue?.abilities ?? [];
    return wanted
      ? all.filter((entry) => entry.name.toLowerCase().includes(wanted))
      : all;
  }, [catalogue, query]);

  const add = async (entry: AbilityCatalogueEntry) => {
    setAdded((current) => ({ ...current, [entry.id]: "adding" }));
    try {
      const ability = await createAbility({
        worldId,
        name: entry.name,
        description: entry.description,
        classification: entry.classification as AbilityClassification,
        grade: entry.grade,
      });
      onAdded();
      if (entry.rules) {
        try {
          await setAbilityRules(ability.id, entry.rules);
        } catch (err) {
          setAdded((current) => ({
            ...current,
            [entry.id]: {
              problem: `Added without its rules: ${
                err instanceof Error ? err.message : "they were refused."
              }`,
            },
          }));
          return;
        }
      }
      setAdded((current) => ({ ...current, [entry.id]: "added" }));
    } catch (err) {
      setAdded((current) => ({
        ...current,
        [entry.id]: {
          problem: err instanceof Error ? err.message : "It was refused.",
        },
      }));
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="max-h-dvh overflow-y-auto sm:max-w-lg"
        data-testid="ability-catalogue-dialog"
      >
        <div className="grid gap-1 pr-10">
          <DialogTitle>From your game system</DialogTitle>
          <DialogDescription>
            Add one to this world, with the rules its text was read into. You
            can change any of it afterwards.
          </DialogDescription>
        </div>

        {failed ? (
          <p role="alert" className="text-sm">
            The list did not load: {failed}
          </p>
        ) : !catalogue ? (
          <p className="text-sm text-muted-foreground">Loading…</p>
        ) : (
          <div className="grid gap-3">
            <Input
              value={query}
              placeholder="Search by name"
              onChange={(event) => setQuery(event.target.value)}
              data-testid="ability-catalogue-search"
            />
            <ul className="grid gap-1" data-testid="ability-catalogue-list">
              {matching.slice(0, SHOWN).map((entry) => {
                const state = added[entry.id];
                return (
                  <li
                    key={entry.id}
                    className="flex items-center justify-between gap-3 text-sm"
                    data-testid={`ability-catalogue-${entry.id}`}
                  >
                    <span className="grid">
                      <span className="font-medium">{entry.name}</span>
                      <span className="text-xs text-muted-foreground">
                        {entry.summary}
                      </span>
                      {typeof state === "object" ? (
                        <span role="alert" className="text-xs">
                          {state.problem}
                        </span>
                      ) : null}
                    </span>
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      disabled={state === "adding" || state === "added"}
                      onClick={() => void add(entry)}
                      data-testid={`ability-catalogue-add-${entry.id}`}
                    >
                      {state === "added"
                        ? "Added"
                        : state === "adding"
                          ? "Adding…"
                          : "Add"}
                    </Button>
                  </li>
                );
              })}
            </ul>
            {matching.length > SHOWN ? (
              <p className="text-xs text-muted-foreground">
                {matching.length - SHOWN} more; search to narrow the list.
              </p>
            ) : null}
            <p className="text-xs text-muted-foreground">
              {catalogue.attribution}
            </p>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
