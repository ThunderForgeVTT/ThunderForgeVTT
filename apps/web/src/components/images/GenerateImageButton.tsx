import { lazy, Suspense, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { FEATURE_IMAGE_GENERATION } from "@/api/featureFlags";
import type {
  GeneratedImageAsset,
  ImageGenerationTarget,
  ImageShape,
} from "@/api/imageGeneration";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { useImageGeneration } from "@/hooks/useImageGeneration";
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
}: GenerateImageButtonProps) {
  const generation = useImageGeneration(worldId, true);
  const [open, setOpen] = useState(false);
  const [initial, setInitial] = useState<GenerateImageButtonProps["again"]>();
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
          aria-label={`Generate ${slotLabel}${ofWhat ?? ""}`}
          data-testid={testId}
          onClick={() => setOpen(true)}
        >
          Generate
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
          />
        </Suspense>
      ) : null}
    </div>
  );
}
