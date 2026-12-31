import { Badge } from "./badge";
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
} from "./popover";
import {
  leftOutText,
  paintedFromText,
  type PaintedFrom,
} from "./generated-image-mark-text";
import { cn } from "./utils";

/** How a picture was made (spec 112's `ImageGeneration`). */
export interface GenerationRecord {
  prompt: string;
  negativePrompt: string;
  /** Spec 116: false when the model ignored the "leave out" text and it was
   * not passed on; null or absent when used or not known. */
  negativePromptUsed?: boolean | null;
  modelLabel: string | null;
  seed: number | null;
  width: number;
  height: number;
  requestedByName: string;
  assistantClient: string | null;
  createdAt: string;
  /** Spec 129: what it was painted from, in order. */
  references?: PaintedFrom[];
}

export interface GeneratedImageMarkProps {
  /** The record, for whoever may edit the image's target; otherwise null,
   * and the mark says only that the picture was generated. */
  generation?: GenerationRecord | null;
  /** "Generate again from this": opens the dialog with the description. */
  onGenerateAgain?: (record: GenerationRecord) => void;
  className?: string;
  "data-testid"?: string;
}

function when(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? iso
    : date.toLocaleDateString(undefined, { dateStyle: "medium" });
}

/**
 * Spec 112 FR-020: whoever sees a generated picture sees that it was
 * generated. Whoever may edit what it belongs to can open how it was made.
 */
export function GeneratedImageMark({
  generation,
  onGenerateAgain,
  className,
  "data-testid": testId = "generated-image-mark",
}: GeneratedImageMarkProps) {
  if (!generation) {
    return (
      <Badge
        variant="outline"
        className={cn("max-w-full", className)}
        data-testid={testId}
        title="Made by an image generator"
      >
        Generated
      </Badge>
    );
  }
  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          className={cn(
            "inline-flex max-w-full min-w-0 rounded-4xl focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-hidden",
            className,
          )}
          aria-label="Generated. How this was made"
          data-testid={testId}
        >
          <Badge variant="outline" className="cursor-pointer">
            Generated
          </Badge>
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        className="grid gap-2 text-xs"
        data-testid={`${testId}-details`}
      >
        <PopoverHeader>
          <PopoverTitle>How this was made</PopoverTitle>
          <PopoverDescription>
            Asked for by {generation.requestedByName}
            {generation.assistantClient
              ? ` through ${generation.assistantClient}`
              : ""}{" "}
            on {when(generation.createdAt)}.
          </PopoverDescription>
        </PopoverHeader>
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
          <dt className="text-muted-foreground">Description</dt>
          <dd
            className="[overflow-wrap:anywhere]"
            data-testid={`${testId}-prompt`}
          >
            {generation.prompt || "—"}
          </dd>
          {generation.negativePrompt ? (
            <>
              <dt className="text-muted-foreground">Left out</dt>
              <dd
                className="[overflow-wrap:anywhere]"
                data-testid={`${testId}-left-out`}
              >
                {leftOutText(generation)}
              </dd>
            </>
          ) : null}
          {paintedFromText(generation.references) ? (
            <>
              <dt className="text-muted-foreground">Painted from</dt>
              <dd
                className="[overflow-wrap:anywhere]"
                data-testid={`${testId}-painted-from`}
              >
                {paintedFromText(generation.references)}
              </dd>
            </>
          ) : null}
          <dt className="text-muted-foreground">Model</dt>
          <dd className="[overflow-wrap:anywhere]">
            {generation.modelLabel ?? "Not reported"}
          </dd>
          <dt className="text-muted-foreground">Seed</dt>
          <dd>{generation.seed ?? "Not reported"}</dd>
          <dt className="text-muted-foreground">Size</dt>
          <dd>
            {generation.width} × {generation.height}
          </dd>
        </dl>
        {onGenerateAgain ? (
          <button
            type="button"
            className="justify-self-start underline"
            onClick={() => onGenerateAgain(generation)}
            data-testid={`${testId}-again`}
          >
            Generate again from this
          </button>
        ) : null}
      </PopoverContent>
    </Popover>
  );
}
