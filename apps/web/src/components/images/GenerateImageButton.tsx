import { lazy, Suspense, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  FEATURE_IMAGE_GENERATION,
  FEATURE_PICTURE_REFERENCES,
} from "@/api/featureFlags";
import type {
  GeneratedImageAsset,
  ImageGenerationTarget,
  ImageShape,
} from "@/api/imageGeneration";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { useImageGeneration } from "@/hooks/useImageGeneration";
import {
  picturesOf,
  usePicturedViews,
  useReferenceSubjects,
  useSuggestedReferences,
} from "@/hooks/usePictureReferences";
import type { SheetDrawing } from "@/components/images/GenerateImageDialog";
import { generateOffer } from "@/components/images/generateOffer";

const GenerateImageDialog = lazy(() =>
  import("@/components/images/GenerateImageDialog").then((m) => ({
    default: m.GenerateImageDialog,
  })),
);

/**
 * Spec 112: "Generate" beside a slot's Upload, rendered by the caller only
 * where it already offers Upload (the server checks the target exactly as
 * the upload does, regardless). Spec 114 FR-018 (owner, 2026-12-17): shown
 * only while the flag is on and one of the person's own local AI suites is
 * connected; otherwise nothing at all, since the Connections page is where
 * a person learns to connect one. The status is polled, so the button
 * comes and goes within seconds of a suite connecting or dropping, and an
 * open dialog stays open when the suite drops.
 */
export interface GenerateImageButtonProps {
  worldId: string;
  target: ImageGenerationTarget;
  slotLabel: string;
  defaultShape: ImageShape;
  onAccepted: (asset: GeneratedImageAsset) => void;
  /** Names the slot for a screen reader: "for Aria". */
  ofWhat?: string;
  /**
   * Set by "Generate again from this": each new value opens the dialog
   * with it.
   */
  again?: { prompt: string; negativePrompt: string } | null;
  /** Spec 129: set when the picture is a character's reference sheet. */
  sheet?: SheetDrawing;
  /** The description to start from. */
  words?: string;
  /** What the button says; "Generate" unless given. */
  label?: string;
}

export function GenerateImageButton(props: GenerateImageButtonProps) {
  const on = useFeatureFlag(FEATURE_IMAGE_GENERATION);
  if (!on) return null;
  return <GenerateImageButtonOn {...props} />;
}

function GenerateImageButtonOn({
  worldId,
  target,
  slotLabel,
  defaultShape,
  onAccepted,
  ofWhat,
  again,
  sheet,
  words,
  label = "Generate",
}: GenerateImageButtonProps) {
  const generation = useImageGeneration(worldId, true);
  const [open, setOpen] = useState(false);
  const [initial, setInitial] = useState<GenerateImageButtonProps["again"]>();
  // Spec 129: a reference picture is drawn without references itself.
  const referencesOn =
    useFeatureFlag(FEATURE_PICTURE_REFERENCES) &&
    target.kind !== "ACTOR_SHEET" &&
    target.kind !== "PLACE_VIEW";
  const suggested = useSuggestedReferences(
    worldId,
    target,
    referencesOn && open,
  );
  // Only a place has a view suggested; its others are asked for then.
  const views = usePicturedViews(
    target.kind === "LORE_ENTRY" && suggested?.some((r) => r.kind === "VIEW")
      ? target.id
      : null,
  );
  const subjects = useReferenceSubjects(worldId, referencesOn && open);
  const [seenAgain, setSeenAgain] = useState(again);
  if (again !== seenAgain) {
    setSeenAgain(again);
    if (again) {
      setInitial(again);
      setOpen(true);
    }
  }
  const testId = `generate-image-${target.kind.toLowerCase()}-${target.role ?? "image"}`;
  const offer = generateOffer({
    flagOn: true,
    status: generation.status,
    dialogOpen: open,
  });
  if (!offer.button && !offer.dialog) return null;
  return (
    <div className="grid gap-1">
      {offer.button ? (
        <Button
          type="button"
          variant="secondary"
          size="sm"
          className="justify-self-start"
          aria-label={`${label} ${slotLabel}${ofWhat ?? ""}`}
          data-testid={testId}
          onClick={() => setOpen(true)}
        >
          {label}
        </Button>
      ) : null}
      {offer.dialog ? (
        <Suspense fallback={null}>
          <GenerateImageDialog
            open
            onOpenChange={(next) => {
              setOpen(next);
              if (!next) {
                setInitial(null);
                void generation.refetch();
              }
            }}
            target={target}
            slotLabel={slotLabel}
            defaultShape={defaultShape}
            generation={generation}
            onAccepted={onAccepted}
            initial={initial}
            suggested={suggested}
            views={views}
            subjects={subjects}
            picturesOf={picturesOf}
            words={words}
            sheet={sheet}
          />
        </Suspense>
      ) : null}
    </div>
  );
}
