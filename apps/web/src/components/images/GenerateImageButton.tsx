import { lazy, Suspense, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { FEATURE_IMAGE_GENERATION } from "@/api/featureFlags";
import type {
  GeneratedImageAsset,
  ImageGenerationTarget,
  ImageShape,
} from "@/api/imageGeneration";
import { useFeatureFlag } from "@/hooks/useFeatureFlag";
import { useImageGeneration } from "@/hooks/useImageGeneration";

const GenerateImageDialog = lazy(() =>
  import("@/components/images/GenerateImageDialog").then((m) => ({
    default: m.GenerateImageDialog,
  })),
);

/**
 * Spec 112: "Generate" beside a slot's Upload. Shown only while the flag is
 * on, and only where the caller already offers Upload (the server checks
 * the target exactly as the upload does, regardless). Disabled, with how to
 * connect, while none of the person's own local AI suites is connected.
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
  const status = generation.status;
  const testId = `generate-image-${target.kind.toLowerCase()}-${target.role ?? "image"}`;
  if (status === null) return null;
  return (
    <div className="grid gap-1">
      <Button
        type="button"
        variant="secondary"
        size="sm"
        className="justify-self-start"
        disabled={!status.available}
        aria-label={`Generate ${slotLabel}${ofWhat ?? ""}`}
        data-testid={testId}
        onClick={() => setOpen(true)}
      >
        Generate
      </Button>
      {!status.available ? (
        <p
          className="text-xs text-muted-foreground"
          data-testid={`${testId}-why`}
        >
          {status.reason === "NO_GENERATOR_CONNECTED" ? (
            <>
              Connect your local AI suite under{" "}
              <Link to="/settings/connections#local-ai" className="underline">
                Profile → Connections
              </Link>
              .
            </>
          ) : (
            status.message
          )}
        </p>
      ) : null}
      {open ? (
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
