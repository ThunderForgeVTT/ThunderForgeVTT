import { GeneratedImageMark } from "@thunderforge/ui/generated-image-mark.tsx";
import type { ImageProvenance } from "@/api/imageProvenance";

/**
 * Spec 112 FR-020: the generated mark for one image, when it was generated;
 * nothing for an upload. The record opens for whoever may edit the image's
 * target, with "Generate again from this".
 */
export function ImageProvenanceMark({
  mark,
  onGenerateAgain,
  testId,
}: {
  mark: ImageProvenance | undefined;
  onGenerateAgain?: (again: { prompt: string; negativePrompt: string }) => void;
  testId: string;
}) {
  if (!mark?.generated) return null;
  return (
    <GeneratedImageMark
      generation={mark.generation}
      onGenerateAgain={
        onGenerateAgain && mark.generation
          ? (record) =>
              onGenerateAgain({
                prompt: record.prompt,
                negativePrompt: record.negativePrompt,
              })
          : undefined
      }
      data-testid={testId}
    />
  );
}
