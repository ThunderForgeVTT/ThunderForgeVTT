import { Suspense, useCallback, useMemo, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import {
  ACTOR_IMAGE_PORTRAIT,
  getActor,
  setActorAvailability,
  setActorVisibleToPlayers,
  uploadActorImage,
} from "@/api/actors";
import type { AffiliationKind, GalleryActor } from "@/api/actorsGallery";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { portraitOf, tokenImageOf } from "@/pages/world/actor/actorImagery";
import { LazyHeroBuilderDialog } from "@/pages/world/actor/heroBuilderLazy";
import { ActorPreviewPanel } from "@/pages/world/compendium/ActorPreviewPanel";
import { CompendiumIntroduction } from "@/pages/world/compendium/CompendiumSections";
import { CompendiumDestination } from "@/pages/world/destinations/CompendiumDestination";
import type { WorldActorRecord } from "@/types/actor";
import { Button } from "@thunderforge/ui/button.tsx";
import {
  Gallery,
  GallerySkeleton,
  type GalleryEntry,
  type GallerySection,
} from "@thunderforge/ui/gallery/Gallery.tsx";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@thunderforge/ui/select.tsx";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@thunderforge/ui/sheet.tsx";
import { ActorFacts, actorColumns, characterSummary } from "./actorCard";
import { ActorMenu, actorMenuId, type ActorAction } from "./ActorMenu";
import { ActiveFilters, ActorsFilters } from "./ActorsFilters";
import {
  clearNarrowing,
  isNarrowed,
  readChoice,
  toggleFilter,
  writeChoice,
  type ActorsChoice,
  type ActorsGroup,
} from "./actorsChoice";
import { filterActors } from "./actorsFilter";
import { readStoredLook, storeLook, type ActorsLook } from "./actorsLook";
import { ActorsToolbar } from "./ActorsToolbar";
import { ConvertActorDialog } from "./ConvertActorDialog";
import { GiveActorDialog } from "./GiveActorDialog";
import { NewActorActions } from "./NewActorActions";
import { SelectionBar } from "./SelectionBar";
import { SetAffiliationDialog } from "./SetAffiliationDialog";
import { useActorsGallery, type ImagesByActor } from "./useActorsGallery";

const said = (err: unknown, fallback: string) =>
  err instanceof Error && err.message ? err.message : fallback;

function lacksArt(actor: GalleryActor, images: ImagesByActor): string | null {
  const portrait = portraitOf(images[actor.actorId]);
  const token = tokenImageOf(images[actor.actorId]);
  if (portrait && token) return null;
  if (portrait) return "No token";
  return token ? "No portrait" : "No portrait or token";
}

/** Spec 132: `/world/:id/actors`, everyone in the world in one gallery. */
export default function ActorsPage() {
  const { world, isGm } = useWorldFrame();
  const gallery = useActorsGallery(world.id);
  const { data, images, refetch } = gallery;
  const onMade = (label: string, warning?: string | null) => {
    refetch();
    if (warning) toast.warning(warning);
    else toast.success(`${label} added.`);
  };
  return (
    <CompendiumDestination
      area="actors"
      path="actors"
      actions={
        isGm ? (
          <NewActorActions
            worldId={world.id}
            gameSystemId={world.gameSystemId}
            onMade={onMade}
          />
        ) : null
      }
    >
      <div className="grid min-w-0 gap-6" data-testid="world-compendium-page">
        <CompendiumIntroduction worldId={world.id} />
        {gallery.error ? (
          <div
            role="alert"
            className="flex flex-wrap items-center gap-3 text-sm"
            data-testid="actors-error"
          >
            <span>
              {data
                ? "This list may be out of date: the actors couldn't be read again."
                : "The actors couldn't be read."}
            </span>
            <Button variant="outline" onClick={refetch}>
              Try again
            </Button>
          </div>
        ) : null}
        {!data ? (
          gallery.error ? null : (
            <GallerySkeleton label="Loading actors" />
          )
        ) : data.actors.length === 0 ? (
          <p
            className="max-w-[60ch] text-sm text-muted-foreground"
            data-testid="actors-none"
          >
            {isGm
              ? "Nobody lives here yet. Make a player character for someone to pick, or an NPC for them to meet."
              : "There is nobody to see yet. Characters appear here as your party takes shape."}
          </p>
        ) : (
          <ActorsGalleryView
            worldId={world.id}
            isGm={isGm}
            data={data}
            images={images}
            imagesLoaded={gallery.imagesLoaded}
            refetch={refetch}
            mergeImages={gallery.mergeImages}
          />
        )}
      </div>
    </CompendiumDestination>
  );
}

type Open =
  | { kind: "convert" | "give" | "build"; actor: GalleryActor }
  | { kind: "preview"; actor: GalleryActor; record: WorldActorRecord };

function ActorsGalleryView({
  worldId,
  isGm,
  data,
  images,
  imagesLoaded,
  refetch,
  mergeImages,
}: {
  worldId: string;
  isGm: boolean;
  data: NonNullable<ReturnType<typeof useActorsGallery>["data"]>;
} & Pick<
  ReturnType<typeof useActorsGallery>,
  "images" | "imagesLoaded" | "refetch" | "mergeImages"
>) {
  const [params, setParams] = useSearchParams();
  const choice = useMemo(() => readChoice(params), [params]);
  const [look, setLook] = useState<ActorsLook>(readStoredLook);
  const [open, setOpen] = useState<Open | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [ticked, setTicked] = useState<ReadonlySet<string> | null>(null);
  const [setting, setSetting] = useState<AffiliationKind | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const [portraitFor, setPortraitFor] = useState<GalleryActor | null>(null);

  const change = useCallback(
    (update: (current: ActorsChoice) => ActorsChoice) =>
      setParams(
        (current) => writeChoice(current, update(readChoice(current))),
        {
          replace: true,
          preventScrollReset: true,
        },
      ),
    [setParams],
  );
  const shown = useMemo(
    () => filterActors(data.actors, data.fields, choice),
    [data, choice],
  );
  // Only what the list shows can be changed, so nobody changes an actor that
  // a filter has taken out of sight.
  const selected = useMemo(
    () => shown.matches.filter((actor) => ticked?.has(actor.actorId)),
    [shown.matches, ticked],
  );
  const onTick = (actorId: string, on: boolean) =>
    setTicked((current) => {
      const next = new Set(current);
      if (on) next.add(actorId);
      else next.delete(actorId);
      return next;
    });
  const columns = useMemo(
    () => actorColumns(data.fields, isGm),
    [data.fields, isGm],
  );

  const run = async (
    actor: GalleryActor,
    work: () => Promise<unknown>,
    done: string,
    fallback: string,
  ) => {
    setBusyId(actor.actorId);
    try {
      await work();
      toast.success(done);
      refetch();
    } catch (err) {
      toast.error(said(err, fallback));
    } finally {
      setBusyId(null);
    }
  };

  const onAction = (action: ActorAction, actor: GalleryActor) => {
    const { actorId, label } = actor;
    switch (action) {
      case "preview":
        getActor(worldId, actorId)
          .then((record) => {
            if (record) setOpen({ kind: "preview", actor, record });
            else toast.error(`${label} is no longer here.`);
          })
          .catch((err: unknown) =>
            toast.error(said(err, `${label} couldn't be read.`)),
          );
        return;
      case "portrait":
        setPortraitFor(actor);
        fileInput.current?.click();
        return;
      case "offer":
        void run(
          actor,
          () => setActorAvailability(actorId, !actor.offered),
          actor.offered
            ? `Players can no longer pick ${label}.`
            : `Players can pick ${label} now.`,
          "That didn't work.",
        );
        return;
      case "visible":
        void run(
          actor,
          () => setActorVisibleToPlayers(actorId, !actor.visibleToPlayers),
          actor.visibleToPlayers
            ? `${label} is hidden from players.`
            : `Players can see ${label} now.`,
          "That didn't work.",
        );
        return;
      default:
        setOpen({ kind: action, actor });
    }
  };

  const entry = (actor: GalleryActor): GalleryEntry => {
    const unassigned = !actor.isNpc && !actor.player;
    return {
      id: actor.actorId,
      title: actor.label,
      href: `/world/${worldId}/actor/${actor.actorId}/view`,
      portrait: portraitOf(images[actor.actorId])?.thumbnailUrl ?? null,
      incomplete: unassigned,
      summary: actor.isNpc
        ? actor.creatureType
        : characterSummary(actor, data.fields) || null,
      facts: (
        <ActorFacts
          actor={actor}
          lacksArt={
            actor.mayChangeImagery && imagesLoaded
              ? lacksArt(actor, images)
              : null
          }
        />
      ),
      action:
        isGm && unassigned ? (
          <Button
            variant="outline"
            className="max-sm:min-h-11"
            onClick={() => onAction("give", actor)}
            data-testid={`actor-give-${actor.actorId}`}
          >
            Give to a player
          </Button>
        ) : undefined,
      menu: (
        <ActorMenu
          actor={actor}
          worldId={worldId}
          isGm={isGm}
          busy={busyId === actor.actorId}
          onAction={onAction}
        />
      ),
      testId: `actor-${actor.actorId}`,
    };
  };

  const typeWord = data.fields.find((field) => field.key === "TYPE")?.label;
  const groups: { value: ActorsGroup; label: string }[] = [
    ...(typeWord ? [{ value: "type" as const, label: typeWord }] : []),
    { value: "home", label: "Home town" },
    { value: "faction", label: "Faction" },
    { value: "none", label: "Nothing" },
  ];
  const sections: GallerySection<GalleryActor>[] = [
    {
      key: "characters",
      title: "Player characters",
      shape: "card",
      groups: [{ key: "all", items: shown.characters }],
      testId: "actors-characters",
    },
    {
      key: "npcs",
      title: "NPCs",
      shape: "row",
      groups: shown.npcs,
      aside: (
        <Select
          value={choice.group === "type" && !typeWord ? "none" : choice.group}
          onValueChange={(group) =>
            change((current) => ({ ...current, group: group as ActorsGroup }))
          }
        >
          <SelectTrigger
            aria-label="Group NPCs by"
            size="sm"
            className="max-sm:h-11!"
            data-testid="actors-group"
          >
            <span className="text-muted-foreground">Group by</span>
            <SelectValue />
          </SelectTrigger>
          <SelectContent position="popper" align="end">
            {groups.map(({ value, label }) => (
              <SelectItem key={value} value={value}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      ),
      testId: "actors-npcs",
    },
  ];

  const total = data.actors.length;
  const narrowed = isNarrowed(choice);
  const onToggle: Parameters<typeof ActorsFilters>[0]["onToggle"] = (
    key,
    value,
  ) => change((current) => toggleFilter(current, key, value));
  const clear = () => change(clearNarrowing);
  const restoreFocus = (actor: GalleryActor) => () =>
    document.getElementById(actorMenuId(actor.actorId))?.focus();
  const close = () => setOpen(null);

  return (
    <>
      <div className="grid min-w-0 gap-3">
        <ActorsToolbar
          choice={choice}
          counts={shown.counts}
          fields={data.fields}
          isGm={isGm}
          look={look}
          onChoice={(part) => change((current) => ({ ...current, ...part }))}
          onLook={(next) => {
            setLook(next);
            storeLook(next);
          }}
          selecting={ticked !== null}
          onSelecting={(on) => setTicked(on ? new Set() : null)}
        />
        <ActorsFilters
          facets={shown.facets}
          onToggle={onToggle}
          matching={shown.matches.length}
        />
        <div className="flex min-h-8 flex-wrap items-center gap-2">
          <p
            role="status"
            className="mr-2 text-sm text-muted-foreground tabular-nums"
            data-testid="actors-count"
          >
            {narrowed
              ? `${shown.matches.length} of ${total} actors`
              : total === 1
                ? "1 actor"
                : `${total} actors`}
          </p>
          <ActiveFilters facets={shown.facets} onToggle={onToggle} />
          {narrowed ? (
            <Button
              variant="link"
              className="max-sm:min-h-11"
              onClick={clear}
              data-testid="actors-clear"
            >
              Clear search and filters
            </Button>
          ) : null}
        </div>
      </div>
      <Gallery
        label="Actors"
        data-testid="actors-gallery"
        sections={sections}
        entry={entry}
        view={look.view}
        portraits={look.portraits}
        columns={columns}
        selection={
          ticked
            ? {
                selected: new Set(selected.map((actor) => actor.actorId)),
                onToggle: onTick,
              }
            : undefined
        }
        empty={
          <p className="text-sm" data-testid="actors-no-match">
            No actor matches. Try another word, or take a filter away.
          </p>
        }
      />

      {ticked ? (
        <SelectionBar
          count={selected.length}
          shown={shown.matches.length}
          onAll={() =>
            setTicked(new Set(shown.matches.map((actor) => actor.actorId)))
          }
          onSet={setSetting}
          onDone={() => setTicked(null)}
        />
      ) : null}
      {setting ? (
        <SetAffiliationDialog
          worldId={worldId}
          kind={setting}
          actors={selected}
          onClose={() => setSetting(null)}
          onSet={(said) => {
            toast.success(said);
            refetch();
          }}
        />
      ) : null}

      <input
        ref={fileInput}
        type="file"
        accept="image/*"
        hidden
        aria-label={
          portraitFor ? `Portrait for ${portraitFor.label}` : "Portrait"
        }
        data-testid="actors-portrait-input"
        onChange={(event) => {
          const file = event.target.files?.[0];
          // Choosing the same file again must count as a choice.
          event.target.value = "";
          if (!file || !portraitFor) return;
          const { actorId, label } = portraitFor;
          void run(
            portraitFor,
            async () =>
              mergeImages(actorId, [
                await uploadActorImage(actorId, ACTOR_IMAGE_PORTRAIT, file),
              ]),
            `${label} has a new portrait.`,
            "That portrait was refused.",
          );
        }}
      />
      {open?.kind === "convert" ? (
        <ConvertActorDialog
          actor={open.actor}
          onClose={close}
          onConverted={(isNpc) => {
            toast.success(
              isNpc
                ? `${open.actor.label} is an NPC now, hidden from players.`
                : `${open.actor.label} is a player character now. Players can pick it.`,
            );
            refetch();
          }}
          restoreFocus={restoreFocus(open.actor)}
        />
      ) : null}
      {open?.kind === "give" ? (
        <GiveActorDialog
          actor={open.actor}
          worldId={worldId}
          onClose={close}
          onGiven={(username) => {
            toast.success(`${username} plays ${open.actor.label} now.`);
            refetch();
          }}
          restoreFocus={restoreFocus(open.actor)}
        />
      ) : null}
      {open?.kind === "build" ? (
        <Suspense fallback={null}>
          <LazyHeroBuilderDialog
            key={open.actor.actorId}
            open
            worldId={worldId}
            onOpenChange={(next) => {
              if (!next) close();
            }}
            actorId={open.actor.actorId}
            actorLabel={open.actor.label}
            existingRoles={(images[open.actor.actorId] ?? []).map(
              (image) => image.role,
            )}
            onSaved={(saved) => mergeImages(open.actor.actorId, saved)}
          />
        </Suspense>
      ) : null}
      <Sheet
        open={open?.kind === "preview"}
        onOpenChange={(next) => {
          if (!next) close();
        }}
      >
        {open?.kind === "preview" ? (
          <SheetContent
            showCloseButton={false}
            className="overflow-y-auto [&>[data-testid=actor-preview-panel]]:rounded-none [&>[data-testid=actor-preview-panel]]:border-0 [&>[data-testid=actor-preview-panel]]:bg-transparent"
            onCloseAutoFocus={(event) => {
              event.preventDefault();
              restoreFocus(open.actor)();
            }}
          >
            <SheetHeader className="sr-only">
              <SheetTitle>Preview of {open.actor.label}</SheetTitle>
              <SheetDescription>
                A short look, with links to the whole sheet.
              </SheetDescription>
            </SheetHeader>
            <ActorPreviewPanel
              worldId={worldId}
              actor={open.record}
              onClose={close}
            />
          </SheetContent>
        ) : null}
      </Sheet>
    </>
  );
}
