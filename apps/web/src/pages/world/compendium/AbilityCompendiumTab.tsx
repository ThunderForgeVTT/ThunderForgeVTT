import { lazy, Suspense, useEffect, useState } from "react";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { Link } from "react-router-dom";
import {
  createAbility,
  getWorldAbilities,
  suggestAbilityName,
} from "@/api/abilities";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { cn } from "@/lib/utils";
import { hasAbilityCatalogue } from "./systemAbilityCatalogue";
import type {
  AbilityClassification,
  WorldAbilityRecord,
} from "@/types/ability";
import {
  atStart,
  inSentence,
  typeFor,
  type AbilityVocabulary,
} from "@/abilities/vocabulary";

/**
 * The tab holding abilities whose type this world's system does not
 * recognise. Not a type identity — no system can declare it, because it is
 * spelled with characters a manifest id may not contain.
 */
const UNRECOGNISED_TAB = "__unrecognised__";

export interface AbilityCompendiumTabProps {
  worldId: string;
  /** Read the catalogue again whenever this changes (spec 107). */
  refreshKey?: number;
  onSelect: (abilityId: string) => void;
  selectedAbilityId: string | null;
  /** DM/GM-only — gates the create control (FR-002). */
  isGm: boolean;
  /** What this world calls its abilities, assembled by the server (spec 033 FR-006). */
  vocabulary: AbilityVocabulary;
  onCatalogLoaded?: (abilities: WorldAbilityRecord[]) => void;
  /** The world's game system: whether it ships abilities to add (spec 126). */
  gameSystemId?: string | null;
}

// Spec 126 FR-036: its own chunk, and the catalogue it opens another.
const AbilityCatalogueDialog = lazy(() => import("./AbilityCatalogueDialog"));

/**
 * Spec 025 (T025): the Compendium's Abilities tab, replacing spec 011's
 * placeholder — the last one in the Compendium (SC-001).
 *
 * Mirrors `ItemCompendiumTab` (server-side `search`, debounced "did you mean?",
 * GM-gated create), with two additions:
 *
 *   * classifications render through the active system's facet labels
 *     (FR-012), so a 5E-style pack shows "Spell" where Genie might show
 *     "Scroll";
 *   * GM-only abilities carry a visible marker (FR-024d). A player never
 *     receives one — they are filtered server-side (FR-024b) — so this badge
 *     only ever renders for a DM, and is deliberately NOT a client-side
 *     visibility gate.
 *
 * `refreshKey` reads the catalogue again when it changes: spec 107 passes
 * one that goes up when an assistant writes an ability here.
 */
export function AbilityCompendiumTab({
  worldId,
  onSelect,
  selectedAbilityId,
  isGm,
  vocabulary,
  onCatalogLoaded,
  refreshKey,
  gameSystemId,
}: AbilityCompendiumTabProps) {
  const [catalogueOpen, setCatalogueOpen] = useState(false);
  const [abilities, setAbilities] = useState<WorldAbilityRecord[] | null>(null);
  const [error, setError] = useState<Error | null>(null);
  const [query, setQuery] = useState("");
  const [refreshTick, setRefreshTick] = useState(0);
  const [newName, setNewName] = useState("");
  const [newDescription, setNewDescription] = useState("");
  /**
   * The type a new ability will get, once a GM has said otherwise.
   *
   * `null` means "whatever tab I am standing in" (FR-008) — the tab already
   * answered the question, and asking again is the complaint this increment
   * exists to fix. Set only when the GM changes the select by hand.
   */
  const [newClassification, setNewClassification] =
    useState<AbilityClassification | null>(null);
  /**
   * Which type tab is showing.
   *
   * `null` until the vocabulary and the catalogue have both arrived, because
   * the tab set is a function of both: the types the system recognises, plus
   * any type this world holds that it does not (FR-011a, FR-035a).
   */
  const [activeType, setActiveType] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  // Stored against the name it was looked up for. Whether a suggestion is
  // showing right now is then a render-time question ("is this still the
  // name we asked about, and is it still long enough to ask?"), so the
  // effect below never has to null it back out.
  const [loadedSuggestion, setLoadedSuggestion] = useState<{
    worldId: string;
    query: string;
    match: WorldAbilityRecord | null;
  } | null>(null);

  const handleAdd = async () => {
    const name = newName.trim();
    if (!name) {
      return;
    }
    setIsCreating(true);
    try {
      await createAbility({
        worldId,
        name,
        description: newDescription.trim() || undefined,
        classification: newClassification ?? classificationForNew,
      });
      setNewName("");
      setNewDescription("");
      setLoadedSuggestion(null);
      setRefreshTick((current) => current + 1);
    } finally {
      setIsCreating(false);
    }
  };

  // Reset during render rather than at the top of the effect below: this
  // is state derived from the arguments, and doing it in the effect commits
  // one render pairing the new key with the previous key's data.
  useResetOnChange(
    `${worldId}|${query}|${refreshTick}|${refreshKey ?? ""}`,
    () => {
      setAbilities(null);
      setError(null);
    },
  );

  useEffect(() => {
    let active = true;

    getWorldAbilities(worldId, query || undefined)
      .then((result) => {
        if (!active) {
          return;
        }
        setAbilities(result);
        onCatalogLoaded?.(result);
      })
      .catch((err) => {
        if (active) {
          setError(err instanceof Error ? err : new Error(String(err)));
        }
      });

    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [worldId, query, refreshTick, refreshKey]);

  // FR-007: non-blocking "did you mean?" as the DM types — debounced, and it
  // never blocks handleAdd. Duplicate names are explicitly allowed (FR-006).
  const suggestionQuery = newName.trim();
  const suggestion =
    isGm &&
    suggestionQuery.length >= 2 &&
    loadedSuggestion?.worldId === worldId &&
    loadedSuggestion.query === suggestionQuery
      ? loadedSuggestion.match
      : null;

  useEffect(() => {
    const name = newName.trim();
    if (!isGm || name.length < 2) {
      return;
    }
    let active = true;
    const timer = setTimeout(() => {
      suggestAbilityName(worldId, name)
        .then((matches) => {
          if (active) {
            setLoadedSuggestion({
              worldId,
              query: name,
              match: matches[0] ?? null,
            });
          }
        })
        .catch(() => {
          if (active) {
            setLoadedSuggestion({ worldId, query: name, match: null });
          }
        });
    }, 300);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [worldId, newName, isGm]);

  if (error) {
    return (
      <p className="text-sm text-destructive">
        Failed to load abilities: {error.message}
      </p>
    );
  }

  if (abilities === null) {
    return (
      <p className="text-sm text-muted-foreground">
        Loading {inSentence(vocabulary.umbrella.pluralLabel)}…
      </p>
    );
  }

  // Types this world holds abilities of that its system does not recognise.
  //
  // Content authored under another system keeps its type forever (FR-034), so
  // it needs somewhere to live that is not "silently absent" and not "renamed
  // to something the system does recognise". Nothing can write one of these
  // until Increment D drops the CHECK constraint; building the tab now means
  // the day that lands, no ability disappears.
  const unrecognised = [
    ...new Set(
      abilities
        .map((ability) => ability.classification.toLowerCase())
        .filter((id) => !vocabulary.types.some((kind) => kind.id === id)),
    ),
  ];

  const countOf = (typeId: string) =>
    abilities.filter(
      (ability) => ability.classification.toLowerCase() === typeId,
    ).length;

  const typeTabs = vocabulary.types.map((kind) => ({
    id: kind.id,
    label: kind.pluralLabel,
    count: countOf(kind.id),
  }));

  const tabs = [
    ...typeTabs,
    ...(unrecognised.length > 0
      ? [
          {
            id: UNRECOGNISED_TAB,
            label: "Unrecognised",
            count: unrecognised.reduce((sum, id) => sum + countOf(id), 0),
          },
        ]
      : []),
  ];

  const selected =
    activeType && tabs.some((tab) => tab.id === activeType)
      ? activeType
      : (tabs[0]?.id ?? null);

  const visible =
    selected === UNRECOGNISED_TAB
      ? abilities.filter((ability) =>
          unrecognised.includes(ability.classification.toLowerCase()),
        )
      : abilities.filter(
          (ability) => ability.classification.toLowerCase() === selected,
        );

  // FR-013: a type the active system does not recognise cannot be authored,
  // so the unrecognised tab offers no creation. Everything else it offers.
  const canCreateHere =
    isGm && selected !== null && selected !== UNRECOGNISED_TAB;

  // FR-008: creating from inside a tab makes an ability of that tab's type
  // without asking again. The select below still exists for changing one's
  // mind; it simply opens on the answer the tab already implies.
  const classificationForNew: AbilityClassification =
    selected && selected !== UNRECOGNISED_TAB ? selected : "spell";

  // The type the create form is about to author, as the system names it.
  //
  // Read from the select's current value rather than the tab's, because the
  // two are allowed to differ (FR-008) and the form must describe what the
  // button will actually make.
  //
  // The umbrella is the fallback, as it was before any of this: a system
  // declaring no types has no type word to offer, and "Ability name" is then
  // the most specific true thing this form can say. FR-035's rule does not
  // apply here — showing the raw stored identity ("spell") is right for an
  // ability authored under another system, and wrong for a field label on a
  // form about to create one.
  const kindForNew = typeFor(
    vocabulary,
    newClassification ?? classificationForNew,
  );
  const newKindLabel = kindForNew?.label ?? vocabulary.umbrella.label;
  const newKindPluralLabel =
    kindForNew?.pluralLabel ?? vocabulary.umbrella.pluralLabel;

  return (
    <div className="grid gap-3">
      <Input
        type="search"
        placeholder={`Search ${inSentence(vocabulary.umbrella.pluralLabel)} by name or description…`}
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        data-testid="ability-catalog-search-input"
        aria-label={`Search ${inSentence(vocabulary.umbrella.pluralLabel)}`}
      />

      {/* One tab per type this world presents, in the system's order and the
       * system's plural word for it, each carrying the count of what this
       * viewer can see in it (FR-002, FR-004, FR-007). */}
      <div
        role="tablist"
        aria-label={vocabulary.umbrella.pluralLabel}
        className="flex flex-wrap gap-1 border-b border-border"
        data-testid="ability-type-tabs"
      >
        {tabs.map((tab) => (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={selected === tab.id}
            data-testid={`ability-type-tab-${tab.id}`}
            onClick={() => {
              setActiveType(tab.id);
              // Drop a hand-picked type when moving tabs: the new tab is a
              // fresh answer to the same question, and carrying the old one
              // would create a Feat from inside the Spells tab.
              setNewClassification(null);
            }}
            className={cn(
              "rounded-t px-3 py-1.5 text-sm",
              selected === tab.id
                ? "border-b-2 border-primary font-semibold"
                : "text-muted-foreground hover:text-foreground",
            )}
          >
            {tab.label}
            <span
              className="ml-1.5 text-xs text-muted-foreground"
              data-testid={`ability-type-count-${tab.id}`}
            >
              {tab.count}
            </span>
          </button>
        ))}
      </div>

      {visible.length === 0 ? (
        /* FR-009: an empty tab says so and offers creation. It never falls
         * back to listing another type's abilities, which would make the tab
         * a lie about what it contains. */
        <p
          className="text-sm text-muted-foreground"
          data-testid="ability-tab-empty"
        >
          {/*
           * One sentence, one casing rule. These two branches used to
           * disagree: the search branch lowercased the umbrella blindly while
           * the sibling interpolated a type label verbatim, so the same line
           * read "No abilities match" and "No Spells yet." — and the `??`
           * fallback made it "No abilities yet." when the type did not
           * resolve. Both go through `inSentence` now, which lowers an
           * ordinary word and leaves a pack's deliberate capitals alone.
           */}
          {query
            ? `No ${inSentence(vocabulary.umbrella.pluralLabel)} match "${query}".`
            : selected === UNRECOGNISED_TAB
              ? "Nothing here."
              : `No ${inSentence(
                  tabs.find((tab) => tab.id === selected)?.label ??
                    vocabulary.umbrella.pluralLabel,
                )} yet.`}
        </p>
      ) : (
        <div className="overflow-x-auto rounded-lg border border-border">
          <table className="w-full text-sm" data-testid="ability-catalog-table">
            <thead>
              <tr className="border-b border-border bg-muted/50 text-left text-xs tracking-wide text-muted-foreground uppercase">
                <th className="p-2 font-semibold">Name</th>
                {selected === UNRECOGNISED_TAB ? (
                  <th className="p-2 font-semibold">Type</th>
                ) : null}
                <th className="p-2 font-semibold">Description</th>
                <th className="p-2 font-semibold">Actions</th>
              </tr>
            </thead>
            <tbody>
              {/* The tab's own abilities, not the world's. The empty-state
               * gate above already used `visible`; this iterated `abilities`,
               * so a tab with content listed *every* type's rows while its
               * count showed only its own. Both halves were individually
               * right, which is why only a walkthrough with content in two
               * tabs caught it. */}
              {visible.map((ability) => (
                <tr
                  key={ability.id}
                  className={cn(
                    "cursor-pointer border-b border-border last:border-0 hover:bg-muted/40",
                    selectedAbilityId === ability.id && "bg-muted",
                  )}
                  data-testid={`ability-catalog-row-${ability.id}`}
                  onClick={() => onSelect(ability.id)}
                  aria-selected={selectedAbilityId === ability.id}
                >
                  <td className="p-2 font-medium">
                    {ability.name}
                    {ability.gmOnly ? (
                      <span
                        className="ml-2 rounded bg-muted px-1.5 py-0.5 text-xs font-normal text-muted-foreground"
                        data-testid={`ability-gm-only-badge-${ability.id}`}
                        title="Hidden from players"
                      >
                        GM-only
                      </span>
                    ) : null}
                  </td>
                  {selected === UNRECOGNISED_TAB ? (
                    /* The stored identity, plainly (FR-035). Shown only here:
                     * everywhere else the tab already names the type, and a
                     * column repeating it would say it twice. */
                    <td className="p-2 text-muted-foreground">
                      {ability.classification.toLowerCase()}
                    </td>
                  ) : null}
                  <td className="max-w-xs truncate p-2 text-muted-foreground">
                    {ability.description || (
                      <span className="italic">No description</span>
                    )}
                  </td>
                  <td className="p-2">
                    <div
                      className="flex gap-2"
                      onClick={(event) => event.stopPropagation()}
                    >
                      <Button
                        asChild
                        variant="ghost"
                        size="sm"
                        data-testid={`ability-catalog-view-${ability.id}`}
                      >
                        <Link
                          to={`/world/${worldId}/ability/${ability.id}/view`}
                        >
                          View
                        </Link>
                      </Button>
                      {ability.myPermissionLevel !== "VIEWER" ? (
                        <Button
                          asChild
                          variant="ghost"
                          size="sm"
                          data-testid={`ability-catalog-edit-${ability.id}`}
                        >
                          <Link
                            to={`/world/${worldId}/ability/${ability.id}/edit`}
                          >
                            Edit
                          </Link>
                        </Button>
                      ) : null}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {canCreateHere ? (
        <div
          className="grid gap-3 rounded-lg border border-border bg-muted/30 p-4"
          data-testid="ability-create-form"
        >
          {/*
           * The form speaks the type's word, not the umbrella's (spec 033
           * FR-006, extended to the create path).
           *
           * The list, the search and the empty states already did. The form
           * did not, and the owner's report was exactly that gap: standing in
           * Scrolls, the thing that adds a scroll said "New ability name" and
           * "Add Ability". The tab had already answered "which of these am I
           * making?" and the form asked the reader to translate the answer
           * back into the system's book.
           *
           * `newKindLabel` is what the select is *currently* set to rather
           * than the tab's type, because the select is allowed to disagree
           * with the tab (FR-008) — and a form relabelling itself the moment
           * somebody picks Knack is the form telling the truth about what the
           * button will make.
           */}
          <div className="grid gap-1">
            {/* `h3`, under the section's own `h2` and level with the preview
                panel's heading beside it. */}
            <h3
              className="text-sm font-semibold"
              data-testid="ability-create-heading"
            >
              Add a {inSentence(newKindLabel)} to the library
            </h3>
            <p className="max-w-[70ch] text-sm text-muted-foreground">
              It joins this world&apos;s {inSentence(newKindPluralLabel)} for
              anyone here to attach to a character or an item. Names can be
              reused.
            </p>
          </div>
          <div className="grid gap-3 sm:grid-cols-[1fr_auto_1fr_auto] sm:items-end">
            <Field
              label={`${atStart(newKindLabel)} name`}
              htmlFor="new-ability-name"
            >
              <Input
                id="new-ability-name"
                value={newName}
                onChange={(event) => setNewName(event.target.value)}
                placeholder={`New ${inSentence(newKindLabel)} name`}
                disabled={isCreating}
                data-testid="new-ability-name-input"
              />
            </Field>
            <Field
              label={`${atStart(vocabulary.umbrella.label)} type`}
              htmlFor="new-ability-classification"
            >
              <select
                id="new-ability-classification"
                className="h-9 rounded-md border border-border bg-background px-2 text-sm"
                value={newClassification ?? classificationForNew}
                onChange={(event) =>
                  setNewClassification(
                    event.target.value as AbilityClassification,
                  )
                }
                disabled={isCreating}
                data-testid="new-ability-classification-select"
              >
                {/*
                 * The world's own types, in the system's words and the
                 * system's order (FR-004, FR-006), rather than a fixed list of
                 * four in ours.
                 *
                 * Filtered to built-ins for now because the wire type is still
                 * a GraphQL enum and only those four are storable. Increment D
                 * retires the enum and drops the CHECK constraint, and this
                 * filter goes with them — at which point a system's own type
                 * becomes authorable here and nothing else about this control
                 * changes.
                 */}
                {/* Every type this world recognises, built in or declared by
                 * its system (FR-011). The built-in filter that stood here was
                 * a placeholder while the wire type was still a closed enum;
                 * Increment D retired the enum and the CHECK constraint, so a
                 * system's own type is authorable and belongs in this list. */}
                {vocabulary.types.map((kind) => (
                  <option key={kind.id} value={kind.id}>
                    {kind.label}
                  </option>
                ))}
              </select>
            </Field>
            <Field
              label={`${atStart(newKindLabel)} description`}
              htmlFor="new-ability-description"
            >
              <Input
                id="new-ability-description"
                value={newDescription}
                onChange={(event) => setNewDescription(event.target.value)}
                placeholder="Optional"
                disabled={isCreating}
                data-testid="new-ability-description-input"
              />
            </Field>
            <Button
              type="button"
              size="sm"
              icon="spells"
              onClick={() => void handleAdd()}
              disabled={isCreating || !newName.trim()}
              data-testid="add-ability-button"
            >
              Add {atStart(newKindLabel)}
            </Button>
          </div>
          {suggestion ? (
            <p
              className="text-xs text-muted-foreground"
              data-testid="ability-name-suggestion"
            >
              Did you mean{" "}
              <span className="font-medium">{suggestion.name}</span>? Names can
              be reused if that&apos;s intentional.
            </p>
          ) : null}
        </div>
      ) : null}

      {isGm && gameSystemId && hasAbilityCatalogue(gameSystemId) ? (
        <Button
          type="button"
          size="sm"
          variant="secondary"
          className="justify-self-start"
          onClick={() => setCatalogueOpen(true)}
          data-testid="ability-catalogue-open"
        >
          Add from your game system
        </Button>
      ) : null}
      {catalogueOpen && gameSystemId ? (
        <Suspense fallback={null}>
          <AbilityCatalogueDialog
            worldId={worldId}
            gameSystemId={gameSystemId}
            open={catalogueOpen}
            onOpenChange={setCatalogueOpen}
            onAdded={() => setRefreshTick((current) => current + 1)}
          />
        </Suspense>
      ) : null}
    </div>
  );
}
